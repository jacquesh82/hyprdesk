//! Imprimantes et scanners de la machine (MLG-488), pour Réglages →
//! Imprimantes et scanners.
//!
//! Un service du cœur, aligné sur ce que le bureau Linux consomme :
//! - **CUPS** (`crate::cups`) : les files, leur état et leurs consommables
//!   (attributs IPP `marker-*`), les travaux en attente (`lpstat -o`,
//!   annulés par `cancel`), l'imprimante par défaut **de l'utilisateur**
//!   (`lpoptions -d`, écrite dans `~/.cups/lpoptions` : celle que lisent les
//!   applications et la boîte d'impression), la page de test de CUPS ;
//! - **ajout sans pilote** : les imprimantes IPP du réseau se trouvent par
//!   DNS-SD (`ippfind`, donc Avahi) et s'installent en **IPP Everywhere**
//!   (`lpadmin -m everywhere`), le standard que reconnaît toute imprimante
//!   AirPrint ou Mopria ; une adresse `ipp://` ou `ipps://` se saisit aussi.
//!   CUPS sert déjà sans installation les imprimantes découvertes
//!   (`lpstat -e`) : les installer les rend permanentes et réglables ;
//! - gestes d'administration (ajouter, retirer, suspendre, reprendre,
//!   allumer la découverte) par les outils de CUPS et systemctl sous pkexec,
//!   donc par l'agent polkit de hyprdesk ;
//! - **SANE** pour les scanners (`scanimage -L`, eSCL et WSD par
//!   sane-airscan) : une page numérisée en PNG dans le dossier Images.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::cups::{self, Cups, Travail};

/// La page de test de CUPS.
pub const PAGE_DE_TEST: &[&str] = &[
    "/usr/share/cups/data/testprint",
    "/usr/share/cups/data/default-testpage.pdf",
];

/// Avahi, qui sert DNS-SD (la découverte des imprimantes du réseau).
pub const AVAHI: &str = hyprdesk_helper::AVAHI;

/// Ce que montre le volet.
#[derive(Debug, Clone, PartialEq)]
pub struct Etat {
    pub cups: Cups,
    /// Files installées ; les autres de `cups.imprimantes` sont découvertes.
    pub permanentes: Vec<String>,
    pub travaux: Vec<Travail>,
    /// Avahi : `None` absent, `Some(actif)`.
    pub avahi: Option<bool>,
    /// `ippfind` présent.
    pub ippfind: bool,
    pub scanners: Scanners,
}

/// Les scanners vus par SANE.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Scanners {
    /// Pas encore relevés (`scanimage -L` peut prendre une dizaine de
    /// secondes : relevé à part).
    #[default]
    Inconnu,
    /// SANE n'est pas installé (`scanimage` absent).
    Absent,
    Liste(Vec<Scanner>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanner {
    /// Le nom SANE (`airscan:e0:HP Tango`), celui de `scanimage -d`.
    pub id: String,
    /// La description (`eSCL HP Tango ip=192.168.1.125`).
    pub description: String,
}

/// Une imprimante trouvée sur le réseau.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouvée {
    pub uri: String,
    /// Le nom du service DNS-SD (`HP Tango [A1B2C3]`).
    pub nom: String,
    /// Le modèle (`txt ty`).
    pub modèle: String,
}

/// Avahi installé, et en marche ?
fn avahi() -> Option<bool> {
    let o = Command::new("systemctl")
        .args(["show", AVAHI, "-p", "LoadState", "-p", "ActiveState"])
        .env("LC_ALL", "C")
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&o.stdout);
    if t.contains("LoadState=not-found") || !t.contains("LoadState=loaded") {
        return None;
    }
    Some(t.contains("ActiveState=active"))
}

/// Tout ce que montre le volet, sauf les scanners (bloquant).
pub fn lire() -> Etat {
    let c = cups::lire();
    let prêt = c.état == cups::État::Prêt;
    Etat {
        permanentes: if prêt {
            cups::permanentes()
        } else {
            Vec::new()
        },
        travaux: if prêt { cups::travaux() } else { Vec::new() },
        cups: c,
        avahi: avahi(),
        ippfind: crate::launch::executable("ippfind"),
        scanners: Scanners::Inconnu,
    }
}

/// Un nom de file accepté par CUPS d'après un nom libre : lettres, chiffres,
/// `-` et `_`, 127 caractères au plus (`HP Tango [A1B2]` → `HP-Tango-A1B2`).
pub fn nom_de_file(libre: &str) -> String {
    let mut s = String::new();
    for c in libre.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_end_matches('-');
    let s: String = s.chars().take(127).collect();
    if s.is_empty() { "Imprimante".into() } else { s }
}

/// Une adresse d'imprimante sans pilote : `ipp://` ou `ipps://` (et
/// `http(s)://` qu'IPP accepte, `dnssd://` que CUPS donne aux imprimantes
/// découvertes) ; rien d'autre ne s'installe en IPP Everywhere.
pub fn adresse_ipp(s: &str) -> Option<String> {
    let s = s.trim();
    let ok = ["ipp://", "ipps://", "http://", "https://", "dnssd://"]
        .iter()
        .any(|p| s.starts_with(p) && s.len() > p.len());
    (ok && !s.chars().any(|c| c.is_whitespace() || c.is_control())).then(|| s.to_string())
}

/// Lit la sortie de la recherche (`uri\tnom\tmodèle` par ligne), sans
/// doublon d'adresse ; les adresses `ipps` passent devant leurs `ipp`.
pub fn lire_trouvées(sortie: &str) -> Vec<Trouvée> {
    let mut v: Vec<Trouvée> = Vec::new();
    for l in sortie.lines() {
        let mut c = l.split('\t');
        let (Some(uri), nom) = (c.next(), c.next().unwrap_or("")) else {
            continue;
        };
        let uri = uri.trim();
        if adresse_ipp(uri).is_none() || v.iter().any(|t| t.uri == uri) {
            continue;
        }
        let t = Trouvée {
            uri: uri.to_string(),
            nom: nom.trim().to_string(),
            modèle: c.next().unwrap_or("").trim().to_string(),
        };
        // Même imprimante en ipp et ipps : garder la chiffrée.
        if let Some(i) = v.iter().position(|x| x.nom == t.nom && !t.nom.is_empty()) {
            if t.uri.starts_with("ipps://") {
                v[i] = t;
            }
            continue;
        }
        v.push(t);
    }
    v
}

/// Cherche les imprimantes IPP du réseau (DNS-SD, trois secondes).
pub fn chercher() -> Result<Vec<Trouvée>, String> {
    let o = Command::new("ippfind")
        .args([
            "-T",
            "3",
            "_ipps._tcp",
            "_ipp._tcp",
            "--exec",
            "/usr/bin/printf",
        ])
        .args([
            "%s\\t%s\\t%s\\n",
            "{service_uri}",
            "{service_name}",
            "{txt_ty}",
            ";",
        ])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| crate::tr!("ippfind : {e}", e = e.to_string()))?;
    let out = String::from_utf8_lossy(&o.stdout);
    let v = lire_trouvées(&out);
    // ippfind rend 1 quand il n'a rien trouvé.
    if !o.status.success() && v.is_empty() && o.status.code() != Some(1) {
        let err = String::from_utf8_lossy(&o.stderr);
        if err.contains("Bonjour") || err.contains("Avahi") {
            return Err(crate::i18n::tr("découverte impossible : Avahi est arrêté").to_string());
        }
        return Err(err.trim().to_string());
    }
    Ok(v)
}

// ─── Gestes de l'utilisateur ─────────────────────────────────────────────

/// L'imprimante par défaut de l'utilisateur (`~/.cups/lpoptions`).
pub fn par_défaut(file: &str) -> Result<(), String> {
    cups::commande("lpoptions", &["-d", file]).map(|_| ())
}

/// Envoie la page de test de CUPS ; rend l'identifiant du travail.
pub fn page_de_test(file: &str) -> Result<String, String> {
    let p = PAGE_DE_TEST
        .iter()
        .find(|p| Path::new(p).is_file())
        .ok_or_else(|| crate::i18n::tr("page de test de CUPS introuvable").to_string())?;
    let s = cups::commande(
        cups::LP,
        &["-d", file, "-t", crate::i18n::tr("Page de test"), "--", p],
    )?;
    cups::travail_de_lp(&s)
        .map(|(f, n)| format!("{f}-{n}"))
        .ok_or_else(|| s.trim().to_string())
}

/// Annule un travail (les siens ; ceux d'un autre demandent les droits
/// d'administration de CUPS).
pub fn annuler(id: &str) -> Result<(), String> {
    cups::commande("cancel", &[id]).map(|_| ())
}

// ─── Gestes d'administration (pkexec) ────────────────────────────────────

/// Un nom de file sûr pour la ligne de commande.
fn file_sûre(f: &str) -> Result<(), String> {
    if !f.is_empty()
        && f.len() <= 127
        && f.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        && !f.starts_with('-')
    {
        Ok(())
    } else {
        Err(crate::tr!("nom de file invalide : {f}", f = f.to_string()))
    }
}

/// Installe une imprimante sans pilote (IPP Everywhere) et l'active.
pub fn ajouter(file: &str, uri: &str, description: &str) -> Result<(), String> {
    file_sûre(file)?;
    let uri = adresse_ipp(uri)
        .ok_or_else(|| crate::i18n::tr("adresse ipp:// ou ipps:// attendue").to_string())?;
    let d = description.trim();
    let verb = hyprdesk_helper::Verb::PrinterAdd {
        queue: file.to_string(),
        uri: uri.clone(),
        description: d.to_string(),
    };
    // Par hyprdesk-helper (MLG-507), sinon l'ancien chemin tant qu'aucun
    // helper root ne connaît le verbe.
    hyprdesk_helper::client::run_or(&verb, || {
        let mut a = vec!["-p", file, "-E", "-v", &uri, "-m", "everywhere"];
        if !d.is_empty() {
            a.push("-D");
            a.push(d);
        }
        crate::users::pkexec("lpadmin", &a)
    })
}

pub fn retirer(file: &str) -> Result<(), String> {
    file_sûre(file)?;
    let verb = hyprdesk_helper::Verb::PrinterRemove {
        queue: file.to_string(),
    };
    hyprdesk_helper::client::run_or(&verb, || crate::users::pkexec("lpadmin", &["-x", file]))
}

/// Suspend (`false`) ou reprend (`true`) une file.
pub fn activer(file: &str, oui: bool) -> Result<(), String> {
    file_sûre(file)?;
    let verb = hyprdesk_helper::Verb::PrinterEnable {
        queue: file.to_string(),
        enable: oui,
    };
    hyprdesk_helper::client::run_or(&verb, || {
        crate::users::pkexec(if oui { "cupsenable" } else { "cupsdisable" }, &[file])
    })
}

/// Allume Avahi (et au démarrage) : la découverte DNS-SD.
pub fn allumer_avahi() -> Result<(), String> {
    hyprdesk_helper::client::run_or(&hyprdesk_helper::Verb::PrinterDiscovery, || {
        crate::users::pkexec("systemctl", &["enable", "--now", AVAHI])
    })
}

// ─── Scanners (SANE) ─────────────────────────────────────────────────────

/// `scanimage -L` : ``device `airscan:e0:HP Tango' is a eSCL HP Tango``.
pub fn lire_scanners(sortie: &str) -> Vec<Scanner> {
    sortie
        .lines()
        .filter_map(|l| {
            let r = l.trim().strip_prefix("device `")?;
            let (id, reste) = r.split_once('\'')?;
            // Les caméras (v4l) ne sont pas des scanners.
            if id.starts_with("v4l:") {
                return None;
            }
            let description = reste
                .trim()
                .strip_prefix("is a ")
                .unwrap_or(reste.trim())
                .to_string();
            Some(Scanner {
                id: id.to_string(),
                description,
            })
        })
        .collect()
}

/// Lance une commande avec un délai ; rend sa sortie standard.
fn sortie_limitée(cmd: &mut Command, délai: Duration) -> Result<String, String> {
    use std::io::Read;
    let mut child = cmd
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let fin = Instant::now() + délai;
    let statut = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < fin => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(crate::tr!(
                    "pas de réponse en {n} s",
                    n = délai.as_secs().to_string()
                ));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let mut out = String::new();
    let mut err = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err);
    }
    if statut.success() {
        Ok(out)
    } else {
        Err(err
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("échec")
            .trim()
            .to_string())
    }
}

/// Les scanners vus par SANE (réseau compris : jusqu'à 20 s).
pub fn scanners() -> Scanners {
    if !crate::launch::executable("scanimage") {
        return Scanners::Absent;
    }
    match sortie_limitée(Command::new("scanimage").arg("-L"), Duration::from_secs(20)) {
        Ok(s) => Scanners::Liste(lire_scanners(&s)),
        Err(e) => {
            tracing::warn!("scanimage -L : {e}");
            Scanners::Liste(Vec::new())
        }
    }
}

/// Le mode de numérisation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Couleur,
    Gris,
}

/// Le dossier des numérisations : `Images/Numérisations` (dossier XDG des
/// images).
pub fn dossier_numérisations() -> PathBuf {
    let images = Command::new("xdg-user-dir")
        .arg("PICTURES")
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Images")
        });
    images.join(crate::i18n::tr("Numérisations"))
}

/// Numérise une page en PNG ; rend le fichier écrit.
pub fn numériser(scanner: &str, résolution: u32, mode: Mode) -> Result<PathBuf, String> {
    let d = dossier_numérisations();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let f = d.join(format!(
        "{}-{}.png",
        crate::i18n::tr("numérisation"),
        chrono::Local::now().format("%Y-%m-%d-%H%M%S")
    ));
    let r = sortie_limitée(
        Command::new("scanimage")
            .arg("-d")
            .arg(scanner)
            .arg("--format=png")
            .arg(format!("--resolution={résolution}"))
            .arg(format!(
                "--mode={}",
                match mode {
                    Mode::Couleur => "Color",
                    Mode::Gris => "Gray",
                }
            ))
            .arg("-o")
            .arg(&f),
        Duration::from_secs(180),
    );
    match r {
        Ok(_) if f.is_file() => Ok(f),
        Ok(_) => Err(crate::i18n::tr("le scanner n'a rien rendu").to_string()),
        Err(e) => {
            let _ = std::fs::remove_file(&f);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_et_adresses() {
        assert_eq!(nom_de_file("HP Tango [A1B2C3]"), "HP-Tango-A1B2C3");
        assert_eq!(nom_de_file("  Brother/HL-L2350 "), "Brother-HL-L2350");
        assert_eq!(nom_de_file("???"), "Imprimante");
        assert!(file_sûre("HP-Tango").is_ok());
        assert!(file_sûre("-x").is_err());
        assert!(file_sûre("a b").is_err());
        assert!(file_sûre("a;rm").is_err());
        assert_eq!(
            adresse_ipp(" ipp://imprimante.local/ipp/print ").as_deref(),
            Some("ipp://imprimante.local/ipp/print")
        );
        assert!(adresse_ipp("hp:/net/Tango?ip=1.2.3.4").is_none());
        assert!(adresse_ipp("ipp://").is_none());
        assert!(adresse_ipp("ipp://a b").is_none());
    }

    #[test]
    fn imprimantes_trouvées() {
        let v = lire_trouvées(
            "ipp://Tango.local:631/ipp/print\tHP Tango [A1]\tHP Tango\n\
             ipps://Tango.local:443/ipp/print\tHP Tango [A1]\tHP Tango\n\
             ipp://Brother.local:631/ipp/print\tBrother HL\t\n\
             ipp://Brother.local:631/ipp/print\tBrother HL\t\n\
             pas une adresse\tx\ty\n",
        );
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].uri, "ipps://Tango.local:443/ipp/print", "la chiffrée");
        assert_eq!(v[1].nom, "Brother HL");
    }

    #[test]
    fn scanners_lus() {
        let v = lire_scanners(
            "device `airscan:e0:HP Tango' is a eSCL HP Tango ip=192.168.1.125\n\
             device `v4l:/dev/video0' is a Noname Integrated Camera virtual device\n\
             \n",
        );
        assert_eq!(v.len(), 1, "la caméra écartée");
        assert_eq!(v[0].id, "airscan:e0:HP Tango");
        assert_eq!(v[0].description, "eSCL HP Tango ip=192.168.1.125");
    }
}
