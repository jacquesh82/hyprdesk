//! Le compte d'un utilisateur tel que le bureau le montre : son
//! identifiant, son nom complet et son avatar (MLG-426).
//!
//! Un service du cœur, que plusieurs surfaces lisent : la carte du portail
//! Account (`portal_compte_carte`), l'écran de verrouillage (`lock`), et la
//! page de Réglages « Utilisateurs et groupes » quand elle aura son contenu
//! (MLG-438, `src/ui/plugins/users.rs`) — d'où [`lire`] pour un uid
//! quelconque.
//!
//! Les sources, dans l'ordre :
//! - **AccountsService** (`org.freedesktop.Accounts`, bus système) pour le
//!   nom complet et l'avatar choisis dans un panneau de comptes, seulement
//!   s'il tourne déjà : on ne démarre pas un service système pour lire un
//!   nom ([`ACCOUNTS`], `NameHasOwner` d'abord) ;
//! - **passwd** (`getpwuid_r`, NSS compris) : l'identifiant, le dossier
//!   personnel, le nom complet du champ GECOS ;
//! - l'avatar enregistré par AccountsService, lu directement
//!   (`/var/lib/AccountsService/icons/<identifiant>`, lisible de tous), puis
//!   `~/.face` et `~/.face.icon`, comme les gestionnaires de connexion.
//!
//! Un avatar n'est retenu que s'il est une image que le bureau sait montrer
//! ([`format_image`], [`AVATAR_MAX`] octets au plus).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use zbus::zvariant::{OwnedObjectPath, OwnedValue};

/// Le nom d'AccountsService sur le bus système.
pub const ACCOUNTS: &str = "org.freedesktop.Accounts";
/// L'interface d'un compte d'AccountsService.
const ACCOUNTS_USER: &str = "org.freedesktop.Accounts.User";
/// Le dossier des avatars d'AccountsService.
pub const ICÔNES_ACCOUNTS: &str = "/var/lib/AccountsService/icons";
/// Taille la plus grande d'un avatar retenu (octets).
pub const AVATAR_MAX: u64 = 10 * 1024 * 1024;
/// Délai d'AccountsService : au-delà, passwd suffit.
const DÉLAI: Duration = Duration::from_secs(2);

/// D'où vient une information du compte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// AccountsService, en marche.
    AccountsService,
    /// Le champ GECOS de passwd (nom) ; le dossier d'AccountsService lu
    /// directement (avatar).
    Passwd,
    /// `~/.face` ou `~/.face.icon`.
    Face,
    /// Pas de nom complet : l'identifiant le remplace.
    Identifiant,
}

/// L'entrée passwd d'un compte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntréePasswd {
    pub identifiant: String,
    pub gecos: String,
    pub dossier: PathBuf,
}

/// Ce qu'AccountsService dit d'un compte.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Accounts {
    pub nom: Option<String>,
    pub icône: Option<PathBuf>,
}

/// Le compte tel que le bureau le montre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compte {
    pub uid: u32,
    /// L'identifiant de connexion (`jean`).
    pub identifiant: String,
    /// Le nom complet, sinon l'identifiant.
    pub nom: String,
    pub source_nom: Source,
    /// L'avatar, s'il y en a un qui se montre.
    pub avatar: Option<PathBuf>,
    pub source_avatar: Option<Source>,
}

/// Le nom complet d'un champ GECOS (`Jean Dupont,Bureau 3,,` : avant la
/// première virgule), `None` s'il est vide.
pub fn nom_de_gecos(gecos: &str) -> Option<String> {
    gecos
        .split(',')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Les avatars à essayer hors d'AccountsService, dans l'ordre : celui
/// qu'il a enregistré, puis `~/.face` et `~/.face.icon`.
pub fn avatars_candidats(identifiant: &str, dossier: &Path) -> Vec<(PathBuf, Source)> {
    let mut v = Vec::new();
    // Un identifiant qui sortirait du dossier n'est pas un nom de fichier.
    if !identifiant.is_empty() && !identifiant.contains('/') && identifiant != ".." {
        v.push((Path::new(ICÔNES_ACCOUNTS).join(identifiant), Source::Passwd));
    }
    if dossier.is_absolute() {
        v.push((dossier.join(".face"), Source::Face));
        v.push((dossier.join(".face.icon"), Source::Face));
    }
    v
}

/// Le format d'image d'après les premiers octets : ceux que le bureau sait
/// montrer (PNG, JPEG, GIF, WebP, BMP, ICO), `None` pour tout autre contenu.
pub fn format_image(o: &[u8]) -> Option<&'static str> {
    if o.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if o.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpeg")
    } else if o.starts_with(b"GIF87a") || o.starts_with(b"GIF89a") {
        Some("gif")
    } else if o.len() >= 12 && &o[..4] == b"RIFF" && &o[8..12] == b"WEBP" {
        Some("webp")
    } else if o.starts_with(b"BM") && o.len() >= 14 {
        Some("bmp")
    } else if o.starts_with(&[0, 0, 1, 0]) {
        Some("ico")
    } else {
        None
    }
}

/// Le fichier est-il un avatar montrable ? Un fichier ordinaire (lien
/// suivi), non vide, de [`AVATAR_MAX`] octets au plus, lisible, d'un format
/// connu.
pub fn est_un_avatar(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else {
        return false;
    };
    if !m.is_file() || m.len() == 0 || m.len() > AVATAR_MAX {
        return false;
    }
    let mut tête = [0u8; 16];
    let Ok(mut f) = std::fs::File::open(p) else {
        return false;
    };
    let n = f.read(&mut tête).unwrap_or(0);
    format_image(&tête[..n]).is_some()
}

/// Le compte assemblé de ses sources (logique pure) : le nom
/// d'AccountsService, sinon celui de GECOS, sinon l'identifiant ; l'avatar
/// d'AccountsService, sinon le premier des [`avatars_candidats`] que
/// `avatar_ok` retient.
pub fn assembler(
    uid: u32,
    p: &EntréePasswd,
    a: Option<&Accounts>,
    avatar_ok: impl Fn(&Path) -> bool,
) -> Compte {
    let (nom, source_nom) = match a
        .and_then(|a| a.nom.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(n) => (n.to_string(), Source::AccountsService),
        None => match nom_de_gecos(&p.gecos) {
            Some(n) => (n, Source::Passwd),
            None => (p.identifiant.clone(), Source::Identifiant),
        },
    };
    let avatar = a
        .and_then(|a| a.icône.clone())
        .filter(|i| i.is_absolute() && avatar_ok(i))
        .map(|i| (i, Source::AccountsService))
        .or_else(|| {
            avatars_candidats(&p.identifiant, &p.dossier)
                .into_iter()
                .find(|(c, _)| avatar_ok(c))
        });
    Compte {
        uid,
        identifiant: p.identifiant.clone(),
        nom,
        source_nom,
        source_avatar: avatar.as_ref().map(|(_, s)| *s),
        avatar: avatar.map(|(c, _)| c),
    }
}

/// L'entrée passwd de `uid` (`getpwuid_r` : fichiers, systemd-homed, LDAP…).
pub fn passwd(uid: u32) -> Option<EntréePasswd> {
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY : tampons possédés ici, taille passée ; résultat lu seulement
    // s'il n'est pas nul.
    let rc = unsafe { libc::getpwuid_r(uid, &mut pwd, buf.as_mut_ptr(), buf.len(), &mut out) };
    if rc != 0 || out.is_null() {
        return None;
    }
    // SAFETY : les champs pointent dans `buf`, terminés par NUL, ou sont nuls.
    let champ = |p: *const libc::c_char| {
        if p.is_null() {
            String::new()
        } else {
            unsafe { std::ffi::CStr::from_ptr(p) }
                .to_string_lossy()
                .into_owned()
        }
    };
    Some(EntréePasswd {
        identifiant: champ(pwd.pw_name),
        gecos: champ(pwd.pw_gecos),
        dossier: PathBuf::from(champ(pwd.pw_dir)),
    })
}

/// Ce qu'AccountsService dit de `uid`, s'il tourne déjà (jamais activé ici)
/// et répond dans le délai.
pub async fn accounts_service(uid: u32) -> Option<Accounts> {
    tokio::time::timeout(DÉLAI, async {
        let conn = zbus::Connection::system().await.ok()?;
        let dbus = zbus::fdo::DBusProxy::new(&conn).await.ok()?;
        let nom = zbus::names::BusName::try_from(ACCOUNTS).ok()?;
        if !dbus.name_has_owner(nom).await.ok()? {
            return None;
        }
        let r = conn
            .call_method(
                Some(ACCOUNTS),
                "/org/freedesktop/Accounts",
                Some(ACCOUNTS),
                "FindUserById",
                &(i64::from(uid)),
            )
            .await
            .ok()?;
        let chemin: OwnedObjectPath = r.body().deserialize().ok()?;
        let props = zbus::fdo::PropertiesProxy::builder(&conn)
            .destination(ACCOUNTS)
            .ok()?
            .path(chemin)
            .ok()?
            .build()
            .await
            .ok()?;
        let tout = props
            .get_all(zbus::names::InterfaceName::try_from(ACCOUNTS_USER).ok()?)
            .await
            .ok()?;
        Some(accounts_de(&tout))
    })
    .await
    .ok()
    .flatten()
}

/// Les propriétés d'un compte d'AccountsService lues : `RealName` et
/// `IconFile`, vides ignorés.
pub fn accounts_de(p: &HashMap<String, OwnedValue>) -> Accounts {
    let texte = |k: &str| {
        p.get(k)
            .and_then(|v| <&str>::try_from(v).ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    Accounts {
        nom: texte("RealName"),
        icône: texte("IconFile").map(PathBuf::from),
    }
}

/// Le compte de `uid`, `None` sans entrée passwd.
pub async fn lire(uid: u32) -> Option<Compte> {
    let p = tokio::task::spawn_blocking(move || passwd(uid))
        .await
        .ok()
        .flatten()?;
    let a = accounts_service(uid).await;
    tokio::task::spawn_blocking(move || assembler(uid, &p, a.as_ref(), est_un_avatar))
        .await
        .ok()
}

/// Le compte de l'utilisateur courant.
pub async fn courant() -> Option<Compte> {
    // SAFETY : getuid n'échoue pas.
    lire(unsafe { libc::getuid() }).await
}

/// Une vignette de l'avatar, `côté` pixels au plus, prête à montrer.
pub fn vignette(p: &Path, côté: u32) -> Option<iced::widget::image::Handle> {
    let img = ::image::open(p).ok()?.thumbnail(côté, côté).to_rgba8();
    Some(iced::widget::image::Handle::from_rgba(
        img.width(),
        img.height(),
        img.into_raw(),
    ))
}

/// La lettre du disque qui remplace un avatar absent : la première lettre
/// ou le premier chiffre du nom, en capitale ; `?` sans.
pub fn initiale(nom: &str) -> String {
    nom.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    fn entrée(gecos: &str) -> EntréePasswd {
        EntréePasswd {
            identifiant: "user".into(),
            gecos: gecos.into(),
            dossier: PathBuf::from("/home/user"),
        }
    }

    #[test]
    fn nom_du_champ_gecos() {
        assert_eq!(
            nom_de_gecos("Camille Martin,Bureau 3,,").as_deref(),
            Some("Camille Martin")
        );
        assert_eq!(nom_de_gecos("  Camille  ").as_deref(), Some("Camille"));
        assert_eq!(nom_de_gecos(",,,"), None);
        assert_eq!(nom_de_gecos(""), None);
    }

    #[test]
    fn candidats_dans_l_ordre() {
        let c = avatars_candidats("user", Path::new("/home/user"));
        let chemins: Vec<_> = c.iter().map(|(p, _)| p.display().to_string()).collect();
        assert_eq!(
            chemins,
            [
                "/var/lib/AccountsService/icons/user",
                "/home/user/.face",
                "/home/user/.face.icon"
            ]
        );
        assert_eq!(c[0].1, Source::Passwd);
        assert_eq!(c[1].1, Source::Face);
        // Un identifiant qui sortirait du dossier, un dossier relatif : pas
        // de candidat.
        assert!(avatars_candidats("../x", Path::new("")).is_empty());
        assert_eq!(avatars_candidats("", Path::new("/home/user")).len(), 2);
    }

    #[test]
    fn formats_reconnus() {
        assert_eq!(format_image(b"\x89PNG\r\n\x1a\n...."), Some("png"));
        assert_eq!(format_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpeg"));
        assert_eq!(format_image(b"GIF89a.."), Some("gif"));
        assert_eq!(format_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(format_image(b"BM\0\0\0\0\0\0\0\0\0\0\0\0"), Some("bmp"));
        assert_eq!(format_image(&[0, 0, 1, 0, 1, 0]), Some("ico"));
        assert_eq!(format_image(b"<svg/>"), None);
        assert_eq!(format_image(b"#!/bin/sh"), None);
        assert_eq!(format_image(b""), None);
    }

    #[test]
    fn avatar_vérifié_sur_disque() {
        let d = std::env::temp_dir().join(format!("hyprdesk-compte-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let png = d.join("a.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR").unwrap();
        let texte = d.join("b.txt");
        std::fs::write(&texte, b"pas une image").unwrap();
        let vide = d.join("c.png");
        std::fs::write(&vide, b"").unwrap();
        let lien = d.join("lien");
        std::os::unix::fs::symlink(&png, &lien).unwrap();
        assert!(est_un_avatar(&png));
        assert!(est_un_avatar(&lien), "un lien est suivi");
        assert!(!est_un_avatar(&texte));
        assert!(!est_un_avatar(&vide));
        assert!(!est_un_avatar(&d), "un dossier");
        assert!(!est_un_avatar(&d.join("absent")));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn compte_assemblé() {
        let aucun = |_: &Path| false;
        // passwd seul : le nom de GECOS, pas d'avatar.
        let c = assembler(1000, &entrée("Camille Martin,,,"), None, aucun);
        assert_eq!(c.identifiant, "user");
        assert_eq!(c.nom, "Camille Martin");
        assert_eq!(c.source_nom, Source::Passwd);
        assert_eq!((c.avatar, c.source_avatar), (None, None));
        // Sans nom complet : l'identifiant.
        let c = assembler(1000, &entrée(""), None, aucun);
        assert_eq!(
            (c.nom.as_str(), c.source_nom),
            ("user", Source::Identifiant)
        );
        // AccountsService l'emporte, nom et avatar.
        let a = Accounts {
            nom: Some(" Camille M. ".into()),
            icône: Some("/var/lib/AccountsService/icons/user".into()),
        };
        let c = assembler(1000, &entrée("Camille Martin"), Some(&a), |_| true);
        assert_eq!(
            (c.nom.as_str(), c.source_nom),
            ("Camille M.", Source::AccountsService)
        );
        assert_eq!(c.source_avatar, Some(Source::AccountsService));
        // Un nom vide chez AccountsService : celui de GECOS ; son avatar
        // illisible : `~/.face` ensuite.
        let a = Accounts {
            nom: Some("  ".into()),
            icône: Some("/ailleurs/illisible".into()),
        };
        let face = |p: &Path| p.ends_with(".face");
        let c = assembler(1000, &entrée("Camille Martin"), Some(&a), face);
        assert_eq!(c.source_nom, Source::Passwd);
        assert_eq!(c.avatar.as_deref(), Some(Path::new("/home/user/.face")));
        assert_eq!(c.source_avatar, Some(Source::Face));
        // Une icône d'AccountsService en chemin relatif : ignorée.
        let a = Accounts {
            nom: None,
            icône: Some("icône.png".into()),
        };
        let c = assembler(1000, &entrée(""), Some(&a), |_| true);
        assert_eq!(
            c.avatar.as_deref(),
            Some(Path::new("/var/lib/AccountsService/icons/user"))
        );
        assert_eq!(c.source_avatar, Some(Source::Passwd));
    }

    #[test]
    fn propriétés_d_accounts_service() {
        let mut p = HashMap::new();
        p.insert(
            "RealName".to_string(),
            OwnedValue::try_from(Value::from("Camille")).unwrap(),
        );
        p.insert(
            "IconFile".to_string(),
            OwnedValue::try_from(Value::from("")).unwrap(),
        );
        p.insert(
            "Uid".to_string(),
            OwnedValue::try_from(Value::from(1000u64)).unwrap(),
        );
        let a = accounts_de(&p);
        assert_eq!(a.nom.as_deref(), Some("Camille"));
        assert_eq!(a.icône, None);
        assert_eq!(accounts_de(&HashMap::new()), Accounts::default());
    }

    #[test]
    fn initiale_du_disque() {
        assert_eq!(initiale("camille Martin"), "C");
        assert_eq!(initiale("  émile"), "É");
        assert_eq!(initiale("..."), "?");
        assert_eq!(initiale(""), "?");
    }

    /// Le compte courant, s'il a une entrée passwd (pas toujours dans un
    /// conteneur), a un identifiant et un dossier absolu. Rien n'en est
    /// affiché.
    #[test]
    fn compte_courant_lisible() {
        let uid = unsafe { libc::getuid() };
        if let Some(p) = passwd(uid) {
            assert!(!p.identifiant.is_empty());
            assert!(p.dossier.is_absolute());
        }
        assert_eq!(passwd(u32::MAX - 7), None);
    }
}
