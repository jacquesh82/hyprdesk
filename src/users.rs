//! Les comptes et les groupes de la machine (MLG-486), pour Réglages →
//! Utilisateurs et groupes.
//!
//! Un service du cœur, aligné sur ce que lisent les gestionnaires de
//! connexion et les panneaux de comptes :
//! - **AccountsService** (`org.freedesktop.Accounts`, bus système) tient les
//!   comptes : nom complet, avatar, type (standard ou administrateur),
//!   verrouillage, dernière connexion ; ses gestes (créer, supprimer,
//!   renommer, avatar, type, mot de passe) passent par polkit, donc par
//!   l'agent de hyprdesk. Le volet l'active à la demande, comme un panneau
//!   de comptes (le cœur, `crate::compte`, ne l'active jamais pour un nom) ;
//! - **passwd** (`getpwent_r`, NSS compris) donne la liste des comptes de
//!   personnes (`UID_MIN` à `UID_MAX` de `/etc/login.defs`, shell de
//!   connexion), et suffit en lecture sans AccountsService ;
//! - **systemd-logind** (`org.freedesktop.login1`) dit qui a une session
//!   ouverte ;
//! - les **groupes** sont ceux de `/etc/group` (`getgrent_r`) ; les
//!   appartenances et les groupes se changent par `gpasswd`, `groupadd` et
//!   `groupdel` sous pkexec, AccountsService ne tenant pas les groupes.
//!
//! Un mot de passe part haché vers AccountsService (`SetPassword` prend un
//! haché `crypt(3)`) : par libxcrypt, la méthode par défaut du système
//! (yescrypt), jamais en clair sur la ligne de commande ni sur le bus.

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::compte::ACCOUNTS;

/// L'objet racine d'AccountsService.
const ACCOUNTS_PATH: &str = "/org/freedesktop/Accounts";
/// L'interface d'un compte d'AccountsService.
const ACCOUNTS_USER: &str = "org.freedesktop.Accounts.User";
/// systemd-logind.
const LOGIN1: &str = "org.freedesktop.login1";
/// Délai d'une lecture sur le bus système.
const DÉLAI: Duration = Duration::from_secs(5);

/// Les groupes qui donnent l'administration (sudo, polkit), dans l'ordre
/// des distributions : Arch et Fedora `wheel`, Debian et Ubuntu `sudo`.
pub const GROUPES_ADMIN: &[&str] = &["wheel", "sudo", "admin"];

/// Les groupes du système qui comptent pour une personne au bureau, et ce
/// qu'ils ouvrent. Les autres groupes du système (`bin`, `daemon`…) ne sont
/// pas montrés ; les groupes créés pour des personnes (`GID_MIN` et plus)
/// le sont tous.
pub const GROUPES_UTILES: &[(&str, &str)] = &[
    ("wheel", "Administration de la machine (sudo, polkit)"),
    ("sudo", "Administration de la machine (sudo, polkit)"),
    ("adm", "Lecture des journaux du système"),
    ("audio", "Accès direct aux cartes son"),
    ("video", "Accès direct aux cartes graphiques et aux caméras"),
    ("input", "Périphériques d'entrée bruts (claviers, manettes)"),
    ("lp", "Imprimantes"),
    ("scanner", "Scanners"),
    ("uucp", "Ports série (Arduino, modems)"),
    ("dialout", "Ports série (Arduino, modems)"),
    ("plugdev", "Périphériques amovibles"),
    ("network", "Réglages du réseau"),
    ("netdev", "Réglages du réseau"),
    ("docker", "Docker (équivaut à l'administration)"),
    ("libvirt", "Machines virtuelles (libvirt)"),
    ("kvm", "Virtualisation matérielle (KVM)"),
    ("vboxusers", "VirtualBox : périphériques USB"),
    ("wireshark", "Capture du trafic réseau (Wireshark)"),
    ("games", "Jeux"),
];

/// D'où vient la liste des comptes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    /// AccountsService répond : la liste se lit et se change.
    AccountsService,
    /// AccountsService absent : passwd, en lecture.
    #[default]
    Passwd,
}

/// Un compte de personne.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Utilisateur {
    pub uid: u32,
    /// Identifiant de connexion (`camille`).
    pub identifiant: String,
    /// Nom complet, vide s'il n'y en a pas.
    pub nom: String,
    pub avatar: Option<PathBuf>,
    pub admin: bool,
    /// Connexion refusée (compte verrouillé).
    pub verrouillé: bool,
    /// Ouverture sans mot de passe (`PasswordMode` 2).
    pub sans_mot_de_passe: bool,
    /// Dernière connexion (secondes depuis 1970), si AccountsService la sait.
    pub dernière_connexion: Option<i64>,
    /// Une session ouverte en ce moment (logind).
    pub connecté: bool,
    /// Le compte de la session.
    pub courant: bool,
    pub dossier: PathBuf,
    pub shell: String,
    /// L'objet AccountsService du compte, pour ses gestes.
    pub chemin: Option<String>,
    /// Groupes où il figure en plus de son groupe principal.
    pub groupes: Vec<String>,
}

impl Utilisateur {
    /// Le nom à montrer : le nom complet, sinon l'identifiant.
    pub fn nom_montré(&self) -> &str {
        if self.nom.trim().is_empty() {
            &self.identifiant
        } else {
            &self.nom
        }
    }
}

/// Un groupe de `/etc/group`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Groupe {
    pub nom: String,
    pub gid: u32,
    pub membres: Vec<String>,
    /// Groupe du système (sous `GID_MIN`) : on n'en crée ni n'en supprime.
    pub système: bool,
}

/// Ce que le volet montre.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Etat {
    pub source: Source,
    pub utilisateurs: Vec<Utilisateur>,
    /// Groupes montrés : ceux des personnes, puis les groupes utiles du
    /// système présents sur la machine.
    pub groupes: Vec<Groupe>,
    /// Le groupe d'administration de la machine (`wheel`, `sudo`…).
    pub groupe_admin: Option<String>,
    /// Ouvertures automatiques réglées dans AccountsService (GDM, LightDM).
    pub connexion_auto: Vec<String>,
}

/// Une entrée passwd.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passwd {
    pub identifiant: String,
    pub uid: u32,
    pub gid: u32,
    pub gecos: String,
    pub dossier: PathBuf,
    pub shell: String,
}

/// Les bornes des comptes et groupes de personnes (`/etc/login.defs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bornes {
    pub uid_min: u32,
    pub uid_max: u32,
    pub gid_min: u32,
}

impl Default for Bornes {
    fn default() -> Self {
        Bornes {
            uid_min: 1000,
            uid_max: 60000,
            gid_min: 1000,
        }
    }
}

/// Les bornes lues dans le texte de `login.defs` (`UID_MIN 1000`…), les
/// valeurs par défaut de shadow sinon.
pub fn bornes_de(texte: &str) -> Bornes {
    let mut b = Bornes::default();
    for l in texte.lines() {
        let mut m = l.split_whitespace();
        let (Some(k), Some(v)) = (m.next(), m.next()) else {
            continue;
        };
        let Ok(v) = v.parse::<u32>() else { continue };
        match k {
            "UID_MIN" => b.uid_min = v,
            "UID_MAX" => b.uid_max = v,
            "GID_MIN" => b.gid_min = v,
            _ => {}
        }
    }
    b
}

pub fn bornes() -> Bornes {
    bornes_de(&std::fs::read_to_string("/etc/login.defs").unwrap_or_default())
}

/// Un shell qui ouvre une session (pas `nologin` ni `false`).
pub fn shell_de_connexion(shell: &str) -> bool {
    let base = shell.rsplit('/').next().unwrap_or(shell);
    !shell.is_empty() && !matches!(base, "nologin" | "false" | "true" | "sync" | "halt")
}

/// Un compte de personne : uid dans les bornes, shell de connexion.
pub fn est_une_personne(p: &Passwd, b: &Bornes) -> bool {
    (b.uid_min..=b.uid_max).contains(&p.uid) && shell_de_connexion(&p.shell)
}

/// Un nom de compte ou de groupe accepté par `useradd` et `groupadd` par
/// défaut : une minuscule ou `_` d'abord, puis minuscules, chiffres, `_`
/// et `-`, 32 caractères au plus.
pub fn nom_valide(n: &str) -> bool {
    let mut c = n.chars();
    let Some(premier) = c.next() else {
        return false;
    };
    n.len() <= 32
        && (premier.is_ascii_lowercase() || premier == '_')
        && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Un identifiant proposé d'après un nom complet : « Camille Martin » →
/// `camille`, accents retirés.
pub fn identifiant_proposé(nom: &str) -> String {
    let premier = nom.split_whitespace().next().unwrap_or("");
    let mut s = String::new();
    for c in premier.chars() {
        let c = match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' | 'À' | 'Â' | 'Ä' | 'Á' => 'a',
            'ç' | 'Ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' | 'Î' | 'Ï' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' | 'Ô' | 'Ö' => 'o',
            'ù' | 'û' | 'ü' | 'ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ÿ' | 'ý' => 'y',
            'ñ' | 'Ñ' => 'n',
            c => c.to_ascii_lowercase(),
        };
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' {
            s.push(c);
        }
    }
    let s = s.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-');
    s.chars().take(32).collect()
}

/// Le texte d'un champ C (vide s'il est nul).
fn champ(p: *const libc::c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        // SAFETY : chaîne terminée par NUL, dans le tampon de l'appel.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

/// Toutes les entrées passwd (fichiers, systemd-homed, LDAP… par NSS).
pub fn passwd_tous() -> Vec<Passwd> {
    let mut v = Vec::new();
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    // SAFETY : setpwent/getpwent_r/endpwent dans un même fil ; tampons
    // possédés ici ; résultat lu seulement s'il n'est pas nul.
    unsafe {
        libc::setpwent();
        loop {
            let mut pwd: libc::passwd = std::mem::zeroed();
            let mut out: *mut libc::passwd = std::ptr::null_mut();
            let rc = libc::getpwent_r(&mut pwd, buf.as_mut_ptr(), buf.len(), &mut out);
            if rc == libc::ERANGE && buf.len() < 1 << 20 {
                buf.resize(buf.len() * 2, 0);
                continue;
            }
            if rc != 0 || out.is_null() {
                break;
            }
            v.push(Passwd {
                identifiant: champ(pwd.pw_name),
                uid: pwd.pw_uid,
                gid: pwd.pw_gid,
                gecos: champ(pwd.pw_gecos),
                dossier: PathBuf::from(champ(pwd.pw_dir)),
                shell: champ(pwd.pw_shell),
            });
        }
        libc::endpwent();
    }
    v
}

/// Tous les groupes (par NSS).
pub fn groupes_tous(b: &Bornes) -> Vec<Groupe> {
    let mut v = Vec::new();
    let mut buf = vec![0 as libc::c_char; 64 * 1024];
    // SAFETY : comme `passwd_tous` ; `gr_mem` est un tableau terminé par nul.
    unsafe {
        libc::setgrent();
        loop {
            let mut grp: libc::group = std::mem::zeroed();
            let mut out: *mut libc::group = std::ptr::null_mut();
            let rc = libc::getgrent_r(&mut grp, buf.as_mut_ptr(), buf.len(), &mut out);
            if rc == libc::ERANGE && buf.len() < 1 << 22 {
                buf.resize(buf.len() * 2, 0);
                continue;
            }
            if rc != 0 || out.is_null() {
                break;
            }
            let mut membres = Vec::new();
            let mut m = grp.gr_mem;
            while !m.is_null() && !(*m).is_null() {
                membres.push(champ(*m));
                m = m.add(1);
            }
            v.push(Groupe {
                nom: champ(grp.gr_name),
                gid: grp.gr_gid,
                membres,
                système: grp.gr_gid < b.gid_min,
            });
        }
        libc::endgrent();
    }
    v
}

/// Les groupes à montrer, dans l'ordre : ceux des personnes (`GID_MIN` à
/// `UID_MAX`, hors groupes principaux d'un seul compte qui portent son
/// nom), par nom, puis les groupes utiles du système, dans l'ordre de
/// [`GROUPES_UTILES`].
pub fn groupes_montrés(tous: &[Groupe], personnes: &[Passwd], b: &Bornes) -> Vec<Groupe> {
    let principaux: HashSet<(u32, &str)> = personnes
        .iter()
        .map(|p| (p.gid, p.identifiant.as_str()))
        .collect();
    let mut perso: Vec<Groupe> = tous
        .iter()
        .filter(|g| (b.gid_min..=b.uid_max).contains(&g.gid))
        // Le groupe privé d'un compte (même nom, son groupe principal, sans
        // autre membre) n'apprend rien.
        .filter(|g| !(principaux.contains(&(g.gid, g.nom.as_str())) && g.membres.is_empty()))
        .cloned()
        .collect();
    perso.sort_by(|a, b| a.nom.cmp(&b.nom));
    let mut sys: Vec<Groupe> = Vec::new();
    for (n, _) in GROUPES_UTILES {
        if let Some(g) = tous.iter().find(|g| g.nom == *n && g.gid < b.gid_min)
            && !sys.iter().any(|s| s.nom == g.nom)
        {
            sys.push(g.clone());
        }
    }
    perso.extend(sys);
    perso
}

/// Ce que dit un groupe utile du système (clé de traduction), `None` pour
/// les autres.
pub fn rôle_du_groupe(nom: &str) -> Option<&'static str> {
    GROUPES_UTILES
        .iter()
        .find(|(n, _)| *n == nom)
        .map(|(_, d)| *d)
}

/// Le groupe d'administration présent parmi `groupes`.
pub fn groupe_admin(groupes: &[Groupe]) -> Option<String> {
    GROUPES_ADMIN
        .iter()
        .find(|n| groupes.iter().any(|g| g.nom == **n))
        .map(|n| n.to_string())
}

/// Ce qu'AccountsService dit d'un compte.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Propriétés {
    pub uid: Option<u32>,
    pub identifiant: Option<String>,
    pub nom: Option<String>,
    pub icône: Option<PathBuf>,
    pub type_compte: Option<i32>,
    pub verrouillé: bool,
    pub mode_mdp: Option<i32>,
    pub dernière_connexion: Option<i64>,
    pub système: bool,
}

/// Les propriétés d'un compte d'AccountsService lues.
pub fn propriétés_de(p: &HashMap<String, OwnedValue>) -> Propriétés {
    let texte = |k: &str| {
        p.get(k)
            .and_then(|v| <&str>::try_from(v).ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let booléen = |k: &str| p.get(k).and_then(|v| bool::try_from(v).ok());
    let entier = |k: &str| p.get(k).and_then(|v| i32::try_from(v).ok());
    Propriétés {
        uid: p
            .get("Uid")
            .and_then(|v| u64::try_from(v).ok())
            .and_then(|u| u32::try_from(u).ok()),
        identifiant: texte("UserName"),
        nom: texte("RealName"),
        icône: texte("IconFile").map(PathBuf::from),
        type_compte: entier("AccountType"),
        verrouillé: booléen("Locked").unwrap_or(false),
        mode_mdp: entier("PasswordMode"),
        dernière_connexion: p
            .get("LoginTime")
            .and_then(|v| i64::try_from(v).ok())
            .filter(|t| *t > 0),
        système: booléen("SystemAccount").unwrap_or(false),
    }
}

/// Le compte assemblé (logique pure) : passwd pour l'identité, AccountsService
/// pour le reste quand il répond, les groupes pour l'administration sans lui.
pub fn assembler(
    p: &Passwd,
    a: Option<(&str, &Propriétés)>,
    groupes: &[Groupe],
    admin: Option<&str>,
    connectés: &HashSet<u32>,
    courant: u32,
    avatar_ok: impl Fn(&Path) -> bool,
) -> Utilisateur {
    let props = a.map(|(_, p)| p);
    let membre_de: Vec<String> = groupes
        .iter()
        .filter(|g| g.membres.contains(&p.identifiant))
        .map(|g| g.nom.clone())
        .collect();
    let admin_par_groupe = admin.is_some_and(|a| {
        membre_de.iter().any(|g| g == a) || groupes.iter().any(|g| g.nom == a && g.gid == p.gid)
    });
    let nom = props
        .and_then(|a| a.nom.clone())
        .or_else(|| crate::compte::nom_de_gecos(&p.gecos))
        .unwrap_or_default();
    let avatar = props
        .and_then(|a| a.icône.clone())
        .filter(|i| i.is_absolute() && avatar_ok(i))
        .or_else(|| {
            crate::compte::avatars_candidats(&p.identifiant, &p.dossier)
                .into_iter()
                .map(|(c, _)| c)
                .find(|c| avatar_ok(c))
        });
    Utilisateur {
        uid: p.uid,
        identifiant: p.identifiant.clone(),
        nom,
        avatar,
        admin: match props.and_then(|a| a.type_compte) {
            Some(t) => t == 1,
            None => admin_par_groupe,
        },
        verrouillé: props.is_some_and(|a| a.verrouillé),
        sans_mot_de_passe: props.and_then(|a| a.mode_mdp) == Some(2),
        dernière_connexion: props.and_then(|a| a.dernière_connexion),
        connecté: connectés.contains(&p.uid),
        courant: p.uid == courant,
        dossier: p.dossier.clone(),
        shell: p.shell.clone(),
        chemin: a.map(|(c, _)| c.to_string()),
        groupes: membre_de,
    }
}

/// Le texte d'une erreur du bus : le message du service s'il en donne un.
pub fn erreur_bus(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(nom, texte, _) => {
            let refus = nom.as_str().ends_with("PermissionDenied")
                || nom.as_str().ends_with("NotAuthorized")
                || nom.as_str().contains("AccessDenied");
            match (refus, texte) {
                (true, _) => crate::i18n::tr("autorisation refusée").to_string(),
                (false, Some(t)) if !t.trim().is_empty() => t.trim().to_string(),
                _ => nom.as_str().to_string(),
            }
        }
        e => e.to_string(),
    }
}

async fn système() -> Result<zbus::Connection, String> {
    zbus::Connection::system()
        .await
        .map_err(|e| crate::tr!("bus système injoignable : {e}", e = e.to_string()))
}

/// AccountsService installé (déjà en marche ou activable) ?
async fn accounts_disponible(conn: &zbus::Connection) -> bool {
    let Ok(dbus) = zbus::fdo::DBusProxy::new(conn).await else {
        return false;
    };
    let Ok(nom) = zbus::names::BusName::try_from(ACCOUNTS) else {
        return false;
    };
    if dbus.name_has_owner(nom).await.unwrap_or(false) {
        return true;
    }
    dbus.list_activatable_names()
        .await
        .map(|l| l.iter().any(|n| n.as_str() == ACCOUNTS))
        .unwrap_or(false)
}

/// Les propriétés d'un objet d'AccountsService.
async fn lire_objet(conn: &zbus::Connection, chemin: &str) -> Option<Propriétés> {
    let props = zbus::fdo::PropertiesProxy::builder(conn)
        .destination(ACCOUNTS)
        .ok()?
        .path(chemin.to_string())
        .ok()?
        .build()
        .await
        .ok()?;
    let tout = props
        .get_all(zbus::names::InterfaceName::try_from(ACCOUNTS_USER).ok()?)
        .await
        .ok()?;
    Some(propriétés_de(&tout))
}

/// Les comptes d'AccountsService, par uid : ceux qu'il connaît
/// (`ListCachedUsers`) et ceux de passwd qu'il n'a pas encore vus
/// (`FindUserById`, qui les lui fait connaître).
async fn lire_accounts(
    conn: &zbus::Connection,
    uids: &[u32],
) -> Result<HashMap<u32, (String, Propriétés)>, zbus::Error> {
    let racine = zbus::Proxy::new(conn, ACCOUNTS, ACCOUNTS_PATH, ACCOUNTS).await?;
    let mut chemins: Vec<OwnedObjectPath> = racine.call("ListCachedUsers", &()).await?;
    let mut out: HashMap<u32, (String, Propriétés)> = HashMap::new();
    for c in chemins.drain(..) {
        if let Some(p) = lire_objet(conn, c.as_str()).await
            && let Some(uid) = p.uid
        {
            out.insert(uid, (c.to_string(), p));
        }
    }
    for uid in uids {
        if out.contains_key(uid) {
            continue;
        }
        if let Ok(c) = racine
            .call::<_, _, OwnedObjectPath>("FindUserById", &(i64::from(*uid)))
            .await
            && let Some(p) = lire_objet(conn, c.as_str()).await
        {
            out.insert(*uid, (c.to_string(), p));
        }
    }
    Ok(out)
}

/// Les uid qui ont une session ouverte (logind `ListUsers`).
async fn connectés(conn: &zbus::Connection) -> HashSet<u32> {
    let Ok(p) = zbus::Proxy::new(
        conn,
        LOGIN1,
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await
    else {
        return HashSet::new();
    };
    p.call::<_, _, Vec<(u32, String, OwnedObjectPath)>>("ListUsers", &())
        .await
        .map(|v| v.into_iter().map(|(uid, _, _)| uid).collect())
        .unwrap_or_default()
}

/// Les comptes ouverts automatiquement selon AccountsService.
async fn connexion_auto(conn: &zbus::Connection) -> Vec<String> {
    let Ok(p) = zbus::Proxy::new(conn, ACCOUNTS, ACCOUNTS_PATH, ACCOUNTS).await else {
        return Vec::new();
    };
    let Ok(l) = p
        .get_property::<Vec<OwnedObjectPath>>("AutomaticLoginUsers")
        .await
    else {
        return Vec::new();
    };
    let mut v = Vec::new();
    for c in l {
        if let Some(n) = lire_objet(conn, c.as_str())
            .await
            .and_then(|p| p.identifiant)
        {
            v.push(n);
        }
    }
    v
}

/// Tout ce que montre le volet.
pub async fn lire() -> Etat {
    let (personnes, groupes, b) = tokio::task::spawn_blocking(|| {
        let b = bornes();
        let mut p: Vec<Passwd> = passwd_tous()
            .into_iter()
            .filter(|p| est_une_personne(p, &b))
            .collect();
        p.sort_by_key(|p| p.uid);
        p.dedup_by_key(|p| p.uid);
        (p, groupes_tous(&b), b)
    })
    .await
    .unwrap_or_default();
    // SAFETY : getuid n'échoue pas.
    let courant = unsafe { libc::getuid() };
    let (source, accounts, connectés, auto) = match système().await {
        Ok(conn) => {
            let connectés = connectés(&conn).await;
            let lu = if accounts_disponible(&conn).await {
                let uids: Vec<u32> = personnes.iter().map(|p| p.uid).collect();
                tokio::time::timeout(DÉLAI, lire_accounts(&conn, &uids))
                    .await
                    .ok()
                    .and_then(Result::ok)
            } else {
                None
            };
            match lu {
                Some(a) => {
                    let auto = connexion_auto(&conn).await;
                    (Source::AccountsService, a, connectés, auto)
                }
                None => (Source::Passwd, HashMap::new(), connectés, Vec::new()),
            }
        }
        Err(_) => (Source::Passwd, HashMap::new(), HashSet::new(), Vec::new()),
    };
    // Comptes d'AccountsService hors passwd énuméré (annuaire sans
    // énumération) : leur entrée passwd lue une à une.
    let mut personnes = personnes;
    for (uid, (_, p)) in &accounts {
        if p.système || personnes.iter().any(|x| x.uid == *uid) {
            continue;
        }
        let uid = *uid;
        if let Ok(Some(e)) = tokio::task::spawn_blocking(move || crate::compte::passwd(uid)).await {
            personnes.push(Passwd {
                identifiant: e.identifiant,
                uid,
                gid: 0,
                gecos: e.gecos,
                dossier: e.dossier,
                shell: String::new(),
            });
        }
    }
    let admin = groupe_admin(&groupes);
    let montrés = groupes_montrés(&groupes, &personnes, &b);
    let utilisateurs = tokio::task::spawn_blocking({
        let groupes = groupes.clone();
        let admin = admin.clone();
        move || {
            let mut v: Vec<Utilisateur> = personnes
                .iter()
                .map(|p| {
                    assembler(
                        p,
                        accounts.get(&p.uid).map(|(c, a)| (c.as_str(), a)),
                        &groupes,
                        admin.as_deref(),
                        &connectés,
                        courant,
                        crate::compte::est_un_avatar,
                    )
                })
                .collect();
            // Le compte de la session d'abord, puis par nom.
            v.sort_by(|a, b| {
                b.courant.cmp(&a.courant).then_with(|| {
                    a.nom_montré()
                        .to_lowercase()
                        .cmp(&b.nom_montré().to_lowercase())
                })
            });
            v
        }
    })
    .await
    .unwrap_or_default();
    Etat {
        source,
        utilisateurs,
        groupes: montrés,
        groupe_admin: admin,
        connexion_auto: auto,
    }
}

// ─── Gestes ──────────────────────────────────────────────────────────────

/// Un appel à AccountsService qui peut demander une autorisation : le
/// drapeau « interaction permise » laisse polkit passer par l'agent.
async fn appeler<B, R>(chemin: &str, iface: &str, méthode: &str, corps: &B) -> Result<R, String>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
    R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
{
    let conn = système().await?;
    let p = zbus::Proxy::new(&conn, ACCOUNTS, chemin.to_string(), iface.to_string())
        .await
        .map_err(|e| erreur_bus(&e))?;
    let r: Option<R> = p
        .call_with_flags(
            méthode,
            zbus::proxy::MethodFlags::AllowInteractiveAuth.into(),
            corps,
        )
        .await
        .map_err(|e| erreur_bus(&e))?;
    r.ok_or_else(|| crate::i18n::tr("réponse vide").to_string())
}

/// Crée un compte (le dossier personnel suit, par AccountsService) ; rend
/// son objet.
pub async fn créer(identifiant: String, nom: String, admin: bool) -> Result<String, String> {
    if !nom_valide(&identifiant) {
        return Err(crate::tr!(
            "« {n} » n'est pas un identifiant valable : minuscules, chiffres, - et _, une lettre d'abord.",
            n = identifiant
        ));
    }
    let c: OwnedObjectPath = appeler(
        ACCOUNTS_PATH,
        ACCOUNTS,
        "CreateUser",
        &(identifiant.as_str(), nom.as_str(), i32::from(admin)),
    )
    .await?;
    Ok(c.to_string())
}

/// Supprime un compte, avec ou sans ses fichiers.
pub async fn supprimer(uid: u32, fichiers: bool) -> Result<(), String> {
    // SAFETY : getuid n'échoue pas.
    if uid == 0 || uid == unsafe { libc::getuid() } {
        return Err(
            crate::i18n::tr("le compte de la session ne se supprime pas d'ici").to_string(),
        );
    }
    appeler::<_, ()>(
        ACCOUNTS_PATH,
        ACCOUNTS,
        "DeleteUser",
        &(i64::from(uid), fichiers),
    )
    .await
}

pub async fn renommer(chemin: String, nom: String) -> Result<(), String> {
    appeler::<_, ()>(&chemin, ACCOUNTS_USER, "SetRealName", &(nom.trim(),)).await
}

pub async fn type_admin(chemin: String, admin: bool) -> Result<(), String> {
    appeler::<_, ()>(
        &chemin,
        ACCOUNTS_USER,
        "SetAccountType",
        &(i32::from(admin),),
    )
    .await
}

pub async fn verrouiller(chemin: String, oui: bool) -> Result<(), String> {
    appeler::<_, ()>(&chemin, ACCOUNTS_USER, "SetLocked", &(oui,)).await
}

/// Pose l'avatar : AccountsService le copie dans son dossier. Sans lui
/// (passwd), le compte de la session le reçoit dans `~/.face`.
pub async fn avatar(chemin: Option<String>, fichier: PathBuf) -> Result<(), String> {
    let f = fichier.clone();
    let ok = tokio::task::spawn_blocking(move || crate::compte::est_un_avatar(&f))
        .await
        .unwrap_or(false);
    if !ok {
        return Err(crate::i18n::tr(
            "image illisible : PNG, JPEG, GIF, WebP, BMP ou ICO de 10 Mo au plus",
        )
        .to_string());
    }
    match chemin {
        Some(c) => {
            appeler::<_, ()>(
                &c,
                ACCOUNTS_USER,
                "SetIconFile",
                &(fichier.to_string_lossy().as_ref(),),
            )
            .await
        }
        None => {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or_else(|| "HOME".to_string())?;
            std::fs::copy(&fichier, home.join(".face"))
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
    }
}

/// `crypt_gensalt_rn` et `crypt_rn` de libxcrypt (crypt.h).
type Gensalt = unsafe extern "C" fn(
    prefix: *const libc::c_char,
    count: libc::c_ulong,
    rbytes: *const libc::c_char,
    nrbytes: libc::c_int,
    output: *mut libc::c_char,
    output_size: libc::c_int,
) -> *mut libc::c_char;
type Crypt = unsafe extern "C" fn(
    phrase: *const libc::c_char,
    setting: *const libc::c_char,
    data: *mut libc::c_void,
    size: libc::c_int,
) -> *mut libc::c_char;

/// libxcrypt, chargée au premier mot de passe. Pas de lien à la compilation :
/// son numéro change d'une distribution à l'autre (`.so.1` sous Debian et
/// openSUSE, `.so.2` sous Arch et Fedora), et un paquet fabriqué sur l'une
/// ne démarrait pas sur l'autre.
fn libxcrypt() -> Option<(Gensalt, Crypt)> {
    let lib = [c"libcrypt.so.2", c"libcrypt.so.1"]
        .into_iter()
        // SAFETY : dlopen d'une bibliothèque système par son nom ; la poignée
        // n'est jamais refermée (les fonctions restent valides).
        .map(|n| unsafe { libc::dlopen(n.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) })
        .find(|l| !l.is_null())?;
    // SAFETY : symboles de l'API publique de libxcrypt, les mêmes dans les
    // deux numéros, de la signature déclarée ci-dessus ; nuls écartés.
    unsafe {
        let gensalt = libc::dlsym(lib, c"crypt_gensalt_rn".as_ptr());
        let crypt = libc::dlsym(lib, c"crypt_rn".as_ptr());
        if gensalt.is_null() || crypt.is_null() {
            return None;
        }
        Some((
            std::mem::transmute::<*mut libc::c_void, Gensalt>(gensalt),
            std::mem::transmute::<*mut libc::c_void, Crypt>(crypt),
        ))
    }
}

/// Taille de `struct crypt_data` de libxcrypt.
const CRYPT_DATA: usize = 32768;

/// Le haché `crypt(3)` d'un mot de passe, par la méthode par défaut de
/// libxcrypt (yescrypt) et un sel tiré du système.
pub fn hacher(mot_de_passe: &str) -> Result<String, String> {
    use zeroize::Zeroize;
    let (crypt_gensalt_rn, crypt_rn) =
        libxcrypt().ok_or_else(|| crate::i18n::tr("libxcrypt absente").to_string())?;
    let mut phrase =
        CString::new(mot_de_passe).map_err(|_| crate::i18n::tr("caractère nul").to_string())?;
    let mut sel = [0 as libc::c_char; 128];
    // SAFETY : tampon de sortie possédé, taille passée ; préfixe et octets
    // aléatoires nuls : méthode par défaut, sel tiré par libxcrypt.
    let s = unsafe {
        crypt_gensalt_rn(
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            sel.as_mut_ptr(),
            sel.len() as libc::c_int,
        )
    };
    if s.is_null() {
        return Err(crate::i18n::tr("sel impossible à tirer (libxcrypt)").to_string());
    }
    let mut data = vec![0u8; CRYPT_DATA];
    // SAFETY : `data` a la taille de `struct crypt_data`, possédée ici ; le
    // résultat pointe dans `data`, copié avant qu'il ne soit effacé.
    let h = unsafe {
        crypt_rn(
            phrase.as_ptr(),
            sel.as_ptr(),
            data.as_mut_ptr().cast(),
            CRYPT_DATA as libc::c_int,
        )
    };
    let out = if h.is_null() {
        None
    } else {
        // SAFETY : chaîne terminée par NUL dans `data`.
        Some(unsafe { CStr::from_ptr(h) }.to_string_lossy().into_owned())
    };
    data.zeroize();
    // Effacer la phrase : la rendre en octets, puis les écraser.
    let mut octets = std::mem::take(&mut phrase).into_bytes();
    octets.zeroize();
    match out {
        Some(h) if h.starts_with('$') => Ok(h),
        _ => Err(crate::i18n::tr("hachage refusé (libxcrypt)").to_string()),
    }
}

/// Change le mot de passe d'un compte (haché ici, jamais en clair sur le
/// bus).
pub async fn mot_de_passe(chemin: String, mut clair: String) -> Result<(), String> {
    use zeroize::Zeroize;
    let r = tokio::task::spawn_blocking({
        let c = clair.clone();
        move || {
            let mut c = c;
            let h = hacher(&c);
            c.zeroize();
            h
        }
    })
    .await
    .map_err(|e| e.to_string());
    clair.zeroize();
    let h = r??;
    appeler::<_, ()>(&chemin, ACCOUNTS_USER, "SetPassword", &(h.as_str(), "")).await
}

/// Le programme d'administration des groupes dans les dossiers du système
/// (jamais par le PATH : pkexec le lance en root).
fn programme(nom: &str) -> Option<PathBuf> {
    ["/usr/bin", "/usr/sbin", "/bin", "/sbin"]
        .iter()
        .map(|d| Path::new(d).join(nom))
        .find(|p| p.is_file())
}

/// Lance un outil de shadow en root par pkexec (l'agent polkit de hyprdesk
/// demande l'autorisation).
pub fn pkexec(outil: &str, args: &[&str]) -> Result<(), String> {
    let p = programme(outil).ok_or_else(|| crate::tr!("{o} introuvable", o = outil))?;
    let o = Command::new("pkexec")
        .arg(p)
        .args(args)
        .output()
        .map_err(|e| crate::tr!("pkexec : {e}", e = e.to_string()))?;
    if o.status.success() {
        return Ok(());
    }
    // pkexec : 126 (refusé), 127 (fenêtre d'autorisation fermée).
    match o.status.code() {
        Some(126) | Some(127) => Err(crate::i18n::tr("autorisation refusée").to_string()),
        _ => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
    }
}

/// Ajoute ou retire `identifiant` du groupe.
pub async fn membre(identifiant: String, groupe: String, ajouter: bool) -> Result<(), String> {
    if !nom_valide(&identifiant) || !nom_valide(&groupe) {
        return Err(crate::i18n::tr("nom de compte ou de groupe invalide").to_string());
    }
    tokio::task::spawn_blocking(move || {
        let verb = hyprdesk_helper::Verb::GroupMember {
            login: identifiant.clone(),
            group: groupe.clone(),
            add: ajouter,
        };
        // Par hyprdesk-helper (MLG-507), sinon l'ancien chemin.
        hyprdesk_helper::client::run_or(&verb, || {
            pkexec(
                "gpasswd",
                &[if ajouter { "-a" } else { "-d" }, &identifiant, &groupe],
            )
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

pub async fn créer_groupe(nom: String) -> Result<(), String> {
    if !nom_valide(&nom) {
        return Err(crate::tr!(
            "« {n} » n'est pas un nom de groupe valable : minuscules, chiffres, - et _, une lettre d'abord.",
            n = nom
        ));
    }
    tokio::task::spawn_blocking(move || {
        let verb = hyprdesk_helper::Verb::GroupCreate { name: nom.clone() };
        hyprdesk_helper::client::run_or(&verb, || pkexec("groupadd", &[&nom]))
    })
    .await
    .map_err(|e| e.to_string())?
}

pub async fn supprimer_groupe(nom: String) -> Result<(), String> {
    if !nom_valide(&nom) {
        return Err(crate::i18n::tr("nom de compte ou de groupe invalide").to_string());
    }
    tokio::task::spawn_blocking(move || {
        let verb = hyprdesk_helper::Verb::GroupDelete { name: nom.clone() };
        hyprdesk_helper::client::run_or(&verb, || pkexec("groupdel", &[&nom]))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    fn pw(id: &str, uid: u32, shell: &str) -> Passwd {
        Passwd {
            identifiant: id.into(),
            uid,
            gid: uid,
            gecos: String::new(),
            dossier: PathBuf::from(format!("/home/{id}")),
            shell: shell.into(),
        }
    }

    fn gr(nom: &str, gid: u32, membres: &[&str]) -> Groupe {
        Groupe {
            nom: nom.into(),
            gid,
            membres: membres.iter().map(|s| s.to_string()).collect(),
            système: gid < 1000,
        }
    }

    #[test]
    fn bornes_lues() {
        let b = bornes_de("# x\nUID_MIN\t\t 500\nUID_MAX 30000\nGID_MIN 600\nPASS_MAX_DAYS 99\n");
        assert_eq!(
            b,
            Bornes {
                uid_min: 500,
                uid_max: 30000,
                gid_min: 600
            }
        );
        assert_eq!(bornes_de(""), Bornes::default());
    }

    #[test]
    fn personnes() {
        let b = Bornes::default();
        assert!(est_une_personne(&pw("camille", 1000, "/bin/bash"), &b));
        assert!(!est_une_personne(&pw("git", 1001, "/usr/bin/nologin"), &b));
        assert!(!est_une_personne(&pw("bin", 1, "/bin/sh"), &b));
        assert!(!est_une_personne(&pw("nobody", 65534, "/bin/sh"), &b));
        assert!(!shell_de_connexion(""));
        assert!(!shell_de_connexion("/bin/false"));
        assert!(shell_de_connexion("/usr/bin/zsh"));
    }

    #[test]
    fn noms() {
        assert!(nom_valide("camille"));
        assert!(nom_valide("_svc-2"));
        assert!(!nom_valide(""));
        assert!(!nom_valide("Camille"));
        assert!(!nom_valide("2pac"));
        assert!(!nom_valide("a b"));
        assert!(!nom_valide("a;rm"));
        assert!(!nom_valide(&"a".repeat(33)));
        assert_eq!(identifiant_proposé("Élodie Martin"), "elodie");
        assert_eq!(identifiant_proposé("  François  "), "francois");
        assert_eq!(identifiant_proposé("42"), "");
        assert!(nom_valide(&identifiant_proposé("Zoë")));
    }

    #[test]
    fn groupes_dans_l_ordre() {
        let b = Bornes::default();
        let personnes = vec![
            pw("camille", 1000, "/bin/bash"),
            pw("sam", 1001, "/bin/bash"),
        ];
        let tous = vec![
            gr("root", 0, &[]),
            gr("audio", 92, &["camille"]),
            gr("wheel", 998, &["camille"]),
            gr("camille", 1000, &[]),
            gr("sam", 1001, &[]),
            gr("famille", 1002, &["camille", "sam"]),
            gr("bin", 1, &[]),
        ];
        let m: Vec<String> = groupes_montrés(&tous, &personnes, &b)
            .into_iter()
            .map(|g| g.nom)
            .collect();
        // Groupes privés tus, groupes de personnes d'abord, puis les utiles.
        assert_eq!(m, ["famille", "wheel", "audio"]);
        assert_eq!(groupe_admin(&tous).as_deref(), Some("wheel"));
        assert!(rôle_du_groupe("docker").is_some());
        assert!(rôle_du_groupe("bin").is_none());
    }

    #[test]
    fn compte_assemblé() {
        let groupes = vec![
            gr("wheel", 998, &["camille"]),
            gr("audio", 92, &["camille"]),
        ];
        let mut p = pw("camille", 1000, "/bin/bash");
        p.gecos = "Camille Martin,,,".into();
        let co: HashSet<u32> = [1000].into();
        let aucun = |_: &Path| false;
        // passwd seul : administrateur par le groupe.
        let u = assembler(&p, None, &groupes, Some("wheel"), &co, 1000, aucun);
        assert_eq!(u.nom, "Camille Martin");
        assert!(u.admin && u.connecté && u.courant);
        assert_eq!(u.groupes, ["wheel", "audio"]);
        assert_eq!(u.chemin, None);
        // AccountsService : son type et son nom priment.
        let a = Propriétés {
            nom: Some("Camille M.".into()),
            type_compte: Some(0),
            verrouillé: true,
            mode_mdp: Some(2),
            dernière_connexion: Some(1_700_000_000),
            ..Default::default()
        };
        let u = assembler(
            &p,
            Some(("/org/freedesktop/Accounts/User1000", &a)),
            &groupes,
            Some("wheel"),
            &HashSet::new(),
            0,
            aucun,
        );
        assert_eq!(u.nom_montré(), "Camille M.");
        assert!(!u.admin && u.verrouillé && u.sans_mot_de_passe);
        assert!(!u.connecté && !u.courant);
        assert_eq!(u.dernière_connexion, Some(1_700_000_000));
        assert_eq!(
            u.chemin.as_deref(),
            Some("/org/freedesktop/Accounts/User1000")
        );
        // Sans nom : l'identifiant.
        let u = assembler(&pw("sam", 1001, "/bin/sh"), None, &[], None, &co, 0, aucun);
        assert_eq!(u.nom_montré(), "sam");
        assert!(!u.admin);
    }

    #[test]
    fn propriétés_lues() {
        let mut p: HashMap<String, OwnedValue> = HashMap::new();
        let mut put = |k: &str, v: Value<'_>| {
            p.insert(k.into(), v.try_to_owned().unwrap());
        };
        put("Uid", Value::U64(1000));
        put("UserName", Value::from("camille"));
        put("RealName", Value::from("  "));
        put("AccountType", Value::I32(1));
        put("Locked", Value::Bool(false));
        put("PasswordMode", Value::I32(0));
        put("LoginTime", Value::I64(0));
        put(
            "IconFile",
            Value::from("/var/lib/AccountsService/icons/camille"),
        );
        let a = propriétés_de(&p);
        assert_eq!(a.uid, Some(1000));
        assert_eq!(a.identifiant.as_deref(), Some("camille"));
        assert_eq!(a.nom, None, "nom vide ignoré");
        assert_eq!(a.type_compte, Some(1));
        assert_eq!(a.dernière_connexion, None, "jamais connecté");
        assert!(a.icône.is_some());
    }

    #[test]
    fn haché_par_libxcrypt() {
        let h = hacher("correct horse battery staple").unwrap();
        assert!(h.starts_with('$'), "{h}");
        // Deux hachés du même mot de passe diffèrent (sel tiré).
        assert_ne!(h, hacher("correct horse battery staple").unwrap());
        assert!(hacher("a\0b").is_err());
    }
}
