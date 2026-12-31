//! Cache des médias (icônes distantes, captures) : téléchargés à la
//! demande, gardés sous un plafond (256 Mio par défaut, réglable), les
//! moins récemment servis retirés d'abord.
//!
//! Une URL de métadonnées n'est jamais suivie à l'aveugle (§9.4) : HTTPS
//! seulement, sans identifiants, hôte résolu d'avance et refusé s'il désigne
//! une adresse locale ou privée, connexion épinglée sur l'adresse vérifiée
//! (`curl --resolve`), aucune redirection, taille et durée bornées. Le
//! téléchargement passe par `curl`, comme le reste de hyprdesk.

use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::commande::{executer, trouver_systeme};

/// Plafond par défaut (Mio).
pub const PLAFOND_MIO: u64 = 256;
/// Taille maximale d'un média.
const MEDIA_MAX: u64 = 8 << 20;
const DELAI: Duration = Duration::from_secs(20);

/// Adresse joignable par une métadonnée : ni boucle locale, ni réseau
/// privé, ni lien local, ni adresse non spécifiée.
pub fn adresse_publique(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_multicast()
                || v.is_documentation()
                || o[0] == 0
                // 100.64.0.0/10 (CGNAT)
                || (o[0] == 100 && (o[1] & 0xc0) == 64))
        }
        IpAddr::V6(v) => {
            let s = v.segments();
            if let Some(v4) = v.to_ipv4_mapped() {
                return adresse_publique(IpAddr::V4(v4));
            }
            !(v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                // fc00::/7 (unique local), fe80::/10 (lien local)
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80)
        }
    }
}

/// Hôte et port d'une URL HTTPS acceptable, sinon `None` (autre protocole,
/// identifiants, hôte vide ou nommé `localhost`).
pub fn analyser_url(url: &str) -> Option<(String, u16)> {
    let reste = url.strip_prefix("https://")?;
    let autorite = reste.split(['/', '?', '#']).next()?;
    if autorite.is_empty()
        || autorite.contains('@')
        || url.chars().any(|c| c.is_control() || c == ' ')
    {
        return None;
    }
    let (hote, port) = if let Some(v6) = autorite.strip_prefix('[') {
        let (h, r) = v6.split_once(']')?;
        let port = match r.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None if r.is_empty() => 443,
            None => return None,
        };
        (h.to_string(), port)
    } else {
        match autorite.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse().ok()?),
            None => (autorite.to_string(), 443),
        }
    };
    let h = hote.to_ascii_lowercase();
    if h.is_empty() || h == "localhost" || h.ends_with(".localhost") || h.ends_with(".local") {
        return None;
    }
    Some((h, port))
}

/// Cache des médias.
#[derive(Debug, Clone)]
pub struct Medias {
    dossier: PathBuf,
    plafond: u64,
}

impl Medias {
    pub fn new(dossier: PathBuf, plafond_mio: u64) -> Self {
        Self {
            dossier,
            plafond: plafond_mio.max(1) << 20,
        }
    }

    /// Fichier du cache pour une URL (nom dérivé, jamais tiré de l'URL).
    pub fn chemin(&self, url: &str) -> PathBuf {
        let ext = url
            .rsplit('/')
            .next()
            .and_then(|n| n.rsplit_once('.'))
            .map(|(_, e)| e.to_ascii_lowercase())
            .filter(|e| ["png", "jpg", "jpeg", "svg", "webp", "gif"].contains(&e.as_str()))
            .unwrap_or_else(|| "bin".into());
        self.dossier
            .join(format!("{:016x}.{ext}", crate::fnv1a(url.as_bytes())))
    }

    /// Média en cache, sans réseau ; marqué récemment servi.
    pub fn present(&self, url: &str) -> Option<PathBuf> {
        let p = self.chemin(url);
        if p.is_file() {
            let _ = std::fs::File::options()
                .append(true)
                .open(&p)
                .and_then(|f| f.set_modified(SystemTime::now()));
            Some(p)
        } else {
            None
        }
    }

    /// Le média, téléchargé au besoin.
    pub fn obtenir(&self, url: &str) -> Result<PathBuf, String> {
        if let Some(p) = self.present(url) {
            return Ok(p);
        }
        let (hote, port) =
            analyser_url(url).ok_or_else(|| crate::langue::t("adresse refusée").to_string())?;
        let ip = (hote.as_str(), port)
            .to_socket_addrs()
            .map_err(|e| e.to_string())?
            .map(|a| a.ip())
            .collect::<Vec<_>>();
        if ip.is_empty() || !ip.iter().all(|a| adresse_publique(*a)) {
            return Err(crate::langue::t("adresse refusée").into());
        }
        let curl = trouver_systeme("curl").ok_or("curl")?;
        std::fs::create_dir_all(&self.dossier).map_err(|e| e.to_string())?;
        let dest = self.chemin(url);
        let tmp = dest.with_extension("part");
        let epingle = match ip[0] {
            IpAddr::V6(v) => format!("{hote}:{port}:[{v}]"),
            IpAddr::V4(v) => format!("{hote}:{port}:{v}"),
        };
        let max = MEDIA_MAX.to_string();
        let delai = DELAI.as_secs().to_string();
        let tmp_s = tmp.to_string_lossy().into_owned();
        let s = executer(
            &curl,
            &[
                "--silent",
                "--show-error",
                "--fail",
                "--proto",
                "=https",
                "--max-redirs",
                "0",
                "--max-filesize",
                &max,
                "--max-time",
                &delai,
                "--resolve",
                &epingle,
                "--output",
                &tmp_s,
                "--",
                url,
            ],
            DELAI + Duration::from_secs(5),
        )?;
        let taille = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        if !s.ok() || taille == 0 || taille > MEDIA_MAX {
            let _ = std::fs::remove_file(&tmp);
            return Err(s.stderr.trim().to_string());
        }
        std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
        self.elaguer();
        Ok(dest)
    }

    /// Octets occupés.
    pub fn occupation(&self) -> u64 {
        self.fichiers().iter().map(|(_, n, _)| n).sum()
    }

    fn fichiers(&self) -> Vec<(PathBuf, u64, SystemTime)> {
        std::fs::read_dir(&self.dossier)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| {
                        let m = e.metadata().ok()?;
                        m.is_file().then(|| {
                            (
                                e.path(),
                                m.len(),
                                m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                            )
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Retire les médias les moins récemment servis jusqu'au plafond ;
    /// renvoie les octets libérés.
    pub fn elaguer(&self) -> u64 {
        let mut f = self.fichiers();
        let mut total: u64 = f.iter().map(|(_, n, _)| n).sum();
        if total <= self.plafond {
            return 0;
        }
        f.sort_by_key(|(_, _, t)| *t);
        let mut libere = 0;
        for (p, n, _) in f {
            if total <= self.plafond {
                break;
            }
            if std::fs::remove_file(&p).is_ok() {
                total -= n;
                libere += n;
            }
        }
        libere
    }

    pub fn dossier(&self) -> &Path {
        &self.dossier
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_et_adresses() {
        assert_eq!(
            analyser_url("https://dl.flathub.org/media/x.png"),
            Some(("dl.flathub.org".into(), 443))
        );
        assert_eq!(
            analyser_url("https://h.example:8443/a"),
            Some(("h.example".into(), 8443))
        );
        assert_eq!(
            analyser_url("https://[2001:db8::1]/a").map(|x| x.1),
            Some(443)
        );
        for refusee in [
            "http://h.example/a",
            "file:///etc/passwd",
            "https://user:pw@h.example/a",
            "https://localhost/a",
            "https://x.localhost/a",
            "https://imprimante.local/a",
            "https:///a",
            "https://h.example/a b",
            "javascript:alert(1)",
        ] {
            assert!(analyser_url(refusee).is_none(), "{refusee}");
        }
        for privee in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.1.1",
            "0.0.0.0",
            "100.64.0.1",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!adresse_publique(privee.parse().unwrap()), "{privee}");
        }
        for publique in ["1.1.1.1", "151.101.1.1", "2606:4700::1111"] {
            assert!(adresse_publique(publique.parse().unwrap()), "{publique}");
        }
    }

    #[test]
    fn adresse_locale_refusee_sans_reseau() {
        let d = tempfile::tempdir().unwrap();
        let m = Medias::new(d.path().to_path_buf(), 1);
        // Résolu localement, sans requête : refusé avant tout curl.
        assert!(m.obtenir("https://127.0.0.1/x.png").is_err());
        assert!(m.obtenir("https://[::1]/x.png").is_err());
        assert!(m.obtenir("http://exemple.org/x.png").is_err());
        assert_eq!(m.occupation(), 0);
    }

    #[test]
    fn plafond_et_ordre_de_retrait() {
        let d = tempfile::tempdir().unwrap();
        let m = Medias::new(d.path().to_path_buf(), 1);
        let urls: Vec<String> = (0..3)
            .map(|i| format!("https://h.example/{i}.png"))
            .collect();
        for (i, u) in urls.iter().enumerate() {
            let p = m.chemin(u);
            std::fs::write(&p, vec![0u8; 400 << 10]).unwrap();
            let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 + i as u64);
            std::fs::File::options()
                .append(true)
                .open(&p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
        // Le premier vient d'être servi : il passe devant les autres.
        assert!(m.present(&urls[0]).is_some());
        assert!(m.chemin(&urls[0]).extension().is_some_and(|e| e == "png"));
        let libere = m.elaguer();
        assert_eq!(libere, 400 << 10);
        assert!(m.occupation() <= 1 << 20);
        assert!(m.present(&urls[0]).is_some(), "récemment servi : gardé");
        assert!(m.present(&urls[1]).is_none(), "le plus ancien retiré");
        assert!(m.present(&urls[2]).is_some());
    }
}
