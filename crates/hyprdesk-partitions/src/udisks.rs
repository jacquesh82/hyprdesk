//! Lecture des disques et gestes, par UDisks2 sur le bus système. C'est lui
//! qui demande l'authentification et qui lance `mkfs`, `resize2fs`… : aucun
//! code de hyprdesk ne tourne en root.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hyprdesk_i18n::tr;
use zbus::export::ordered_stream::OrderedStreamExt as _;
use zbus::fdo::{ManagedObjects, ObjectManagerProxy};
use zbus::proxy::MethodFlags;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, Proxy};

use crate::espace::Espace;
use crate::modele::{
    Cle, Disque, Etat, Fs, Geste, MIO, Partition, Retaille, Table, Vise, montage_utilisateur,
    verifier,
};

const SERVICE: &str = "org.freedesktop.UDisks2";
const RACINE: &str = "/org/freedesktop/UDisks2";
const GESTIONNAIRE: &str = "/org/freedesktop/UDisks2/Manager";
const I_GESTIONNAIRE: &str = "org.freedesktop.UDisks2.Manager";
const I_BLOC: &str = "org.freedesktop.UDisks2.Block";
const I_LECTEUR: &str = "org.freedesktop.UDisks2.Drive";
const I_FICHIERS: &str = "org.freedesktop.UDisks2.Filesystem";
const I_TABLE: &str = "org.freedesktop.UDisks2.PartitionTable";
const I_PARTITION: &str = "org.freedesktop.UDisks2.Partition";
const I_ECHANGE: &str = "org.freedesktop.UDisks2.Swapspace";
const I_BOUCLE: &str = "org.freedesktop.UDisks2.Loop";

type Proprietes = HashMap<String, OwnedValue>;
type Options<'a> = HashMap<&'a str, Value<'a>>;

// --- Lecture ---------------------------------------------------------------

fn texte<'a>(p: &'a Proprietes, n: &str) -> &'a str {
    p.get(n)
        .and_then(|v| <&str>::try_from(v).ok())
        .unwrap_or_default()
}

fn vrai(p: &Proprietes, n: &str) -> bool {
    p.get(n)
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or_default()
}

fn nombre(p: &Proprietes, n: &str) -> u64 {
    p.get(n)
        .and_then(|v| {
            u64::try_from(v)
                .or_else(|_| u32::try_from(v).map(u64::from))
                .ok()
        })
        .unwrap_or_default()
}

fn objet<'a>(p: &'a Proprietes, n: &str) -> Option<&'a str> {
    let o: &ObjectPath<'_> = p.get(n)?.downcast_ref().ok()?;
    Some(o.as_str()).filter(|o| *o != "/")
}

fn chemin(mut b: Vec<u8>) -> Option<PathBuf> {
    if b.last() == Some(&0) {
        b.pop();
    }
    let p = PathBuf::from(OsString::from_vec(b));
    p.is_absolute().then_some(p)
}

fn octets(p: &Proprietes, n: &str) -> Option<PathBuf> {
    chemin(Vec::<u8>::try_from(p.get(n)?.try_clone().ok()?).ok()?)
}

fn montages(p: Option<&Proprietes>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = p
        .and_then(|p| p.get("MountPoints"))
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| Vec::<Vec<u8>>::try_from(v).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(chemin)
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Ce que le noyau sait et qu'UDisks2 ne dit pas en un coup.
#[derive(Debug, Default)]
struct Noyau {
    /// Périphériques (nom du noyau) d'un montage du système ou d'un échange.
    systeme: HashSet<String>,
    /// Qui s'appuie sur quoi : chiffrement, LVM, RAID.
    porteurs: HashMap<String, Vec<String>>,
}

fn nom_noyau(p: &str) -> Option<String> {
    let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    (p.starts_with("/dev")).then(|| p.file_name().map(|n| n.to_string_lossy().into_owned()))?
}

impl Noyau {
    fn lire() -> Self {
        let mut n = Self::default();
        // Les champs échappés (`\040`) ne gênent pas : on ne compare que les
        // racines des points de montage.
        for l in std::fs::read_to_string("/proc/self/mountinfo")
            .unwrap_or_default()
            .lines()
        {
            let point = l.split(' ').nth(4).unwrap_or_default();
            let source = l.split(" - ").nth(1).and_then(|r| r.split(' ').nth(1));
            if let Some(nom) = source.and_then(nom_noyau)
                && !montage_utilisateur(Path::new(point))
            {
                n.systeme.insert(nom);
            }
        }
        for l in std::fs::read_to_string("/proc/swaps")
            .unwrap_or_default()
            .lines()
            .skip(1)
        {
            n.systeme
                .extend(l.split_whitespace().next().and_then(nom_noyau));
        }
        for e in std::fs::read_dir("/sys/class/block")
            .into_iter()
            .flatten()
            .flatten()
        {
            let v: Vec<String> = std::fs::read_dir(e.path().join("holders"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|h| h.file_name().to_string_lossy().into_owned())
                .collect();
            if !v.is_empty() {
                n.porteurs
                    .insert(e.file_name().to_string_lossy().into_owned(), v);
            }
        }
        n
    }

    /// `nom`, ou ce qui s'appuie dessus, sert au système.
    fn systeme(&self, nom: &str, profondeur: u8) -> bool {
        self.systeme.contains(nom)
            || (profondeur > 0
                && self
                    .porteurs
                    .get(nom)
                    .is_some_and(|v| v.iter().any(|p| self.systeme(p, profondeur - 1))))
    }

    fn occupe(&self, nom: &str) -> bool {
        self.porteurs.contains_key(nom)
    }
}

/// Les disques décrits par `objets`, sans leur espace occupé.
fn disques(objets: &ManagedObjects, noyau: &Noyau) -> Vec<Disque> {
    let mut v: Vec<Disque> = Vec::new();
    let mut par_disque: HashMap<String, Vec<Partition>> = HashMap::new();
    // Btrfs sur plusieurs disques : le noyau n'en cite qu'un par montage.
    let mut uuid_systeme: HashSet<String> = HashSet::new();
    let lire = |chemin: &OwnedObjectPath| -> Option<Partition> {
        let i = objets.get(chemin)?;
        let b = i.get(I_BLOC)?;
        let appareil = octets(b, "Device")?;
        let nom = appareil.file_name()?.to_string_lossy().into_owned();
        let p = i.get(I_PARTITION);
        let montages = montages(i.get(I_FICHIERS));
        let echange = i.get(I_ECHANGE).is_some_and(|e| vrai(e, "Active"));
        Some(Partition {
            systeme: echange
                || montages.iter().any(|m| !montage_utilisateur(m))
                || noyau.systeme(&nom, 8),
            occupee: noyau.occupe(&nom),
            cle: Cle {
                objet: chemin.as_str().into(),
                id: texte(b, "Id").into(),
                uuid: format!(
                    "{} {}",
                    texte(b, "IdUUID"),
                    p.map_or("", |p| texte(p, "UUID"))
                ),
                decalage: p.map_or(0, |p| nombre(p, "Offset")),
                taille: p.map_or_else(|| nombre(b, "Size"), |p| nombre(p, "Size")),
            },
            nom,
            appareil,
            numero: p.map_or(0, |p| nombre(p, "Number") as u32),
            genre: texte(b, "IdType").into(),
            etiquette: texte(b, "IdLabel").into(),
            montages,
            espace: None,
            declaree: b
                .get("Configuration")
                .and_then(|c| {
                    c.downcast_ref::<&zbus::zvariant::Array<'_>>()
                        .ok()
                        .map(|a| !a.is_empty())
                })
                .unwrap_or_default(),
            etendue: p.is_some_and(|p| vrai(p, "IsContainer")),
            logique: p.is_some_and(|p| vrai(p, "IsContained")),
        })
    };
    for (chemin, i) in objets {
        let Some(b) = i.get(I_BLOC) else { continue };
        if let Some(p) = lire(chemin)
            && p.systeme
            && !texte(b, "IdUUID").is_empty()
        {
            uuid_systeme.insert(texte(b, "IdUUID").into());
        }
        if let Some(t) = i.get(I_PARTITION).and_then(|p| objet(p, "Table"))
            && let Some(p) = lire(chemin)
        {
            par_disque.entry(t.into()).or_default().push(p);
        }
    }
    for (chemin, i) in objets {
        let Some(b) = i.get(I_BLOC) else { continue };
        if i.contains_key(I_PARTITION) || vrai(b, "HintIgnore") {
            continue;
        }
        let Some(tout) = lire(chemin) else { continue };
        let boucle = i.get(I_BOUCLE).and_then(|l| octets(l, "BackingFile"));
        let virtuel = ["zram", "ram", "dm-", "sr", "fd", "nbd"]
            .iter()
            .any(|v| tout.nom.starts_with(v));
        if virtuel || tout.taille() == 0 || (tout.nom.starts_with("loop") && boucle.is_none()) {
            continue;
        }
        let lecteur = objet(b, "Drive");
        let l = lecteur
            .and_then(|l| OwnedObjectPath::try_from(l).ok())
            .and_then(|l| objets.get(&l)?.get(I_LECTEUR));
        let modele = match (&boucle, l) {
            (Some(f), _) => f
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            (None, Some(l)) => format!("{} {}", texte(l, "Vendor"), texte(l, "Model"))
                .trim()
                .to_string(),
            // UDisks2 ne rattache pas toujours un NVMe à son lecteur.
            (None, None) => {
                std::fs::read_to_string(format!("/sys/class/block/{}/device/model", tout.nom))
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            }
        };
        let table = i.get(I_TABLE).map(|t| texte(t, "Type"));
        let entier = table.is_none() && !tout.genre.is_empty();
        let mut partitions = par_disque.remove(chemin.as_str()).unwrap_or_default();
        partitions.sort_by_key(|p| (p.debut(), !p.etendue));
        if entier || (table.is_none() && (tout.systeme || tout.occupee)) {
            partitions = vec![tout.clone()];
        }
        for p in &mut partitions {
            let uuid = p.cle.uuid.split(' ').next().unwrap_or_default();
            p.systeme |= uuid_systeme.contains(uuid);
        }
        let connu = table.and_then(Table::de);
        v.push(Disque {
            nom: tout.nom,
            appareil: tout.appareil,
            modele,
            table: connu,
            table_inconnue: table.is_some() && connu.is_none(),
            amovible: l.is_some_and(|l| {
                texte(l, "ConnectionBus") == "usb"
                    || vrai(l, "Removable")
                    || vrai(l, "MediaRemovable")
            }),
            lecture_seule: vrai(b, "ReadOnly"),
            lecteur: l
                .filter(|l| vrai(l, "CanPowerOff"))
                .and(lecteur)
                .map(str::to_string),
            entier: !partitions.is_empty() && table.is_none(),
            partitions,
            cle: tout.cle,
        });
    }
    v.sort_by(|a, b| (a.systeme(), &a.nom).cmp(&(b.systeme(), &b.nom)));
    v
}

async fn connexion() -> Result<Connection, String> {
    Connection::system().await.map_err(erreur)
}

async fn relire(c: &Connection) -> Result<Vec<Disque>, String> {
    let lecture = async {
        ObjectManagerProxy::builder(c)
            .destination(SERVICE)?
            .path(RACINE)?
            .build()
            .await?
            .get_managed_objects()
            .await
            .map_err(zbus::Error::from)
    };
    let objets = tokio::time::timeout(Duration::from_secs(10), lecture)
        .await
        .map_err(|_| tr("UDisks2 ne répond pas.").to_string())?
        .map_err(|e| match e {
            zbus::Error::FDO(e) if matches!(*e, zbus::fdo::Error::ServiceUnknown(_)) => {
                tr("UDisks2 n'est pas installé : il lit et modifie les disques.").to_string()
            }
            e => erreur(e),
        })?;
    tokio::task::spawn_blocking(move || {
        let mut v = disques(&objets, &Noyau::lire());
        for p in v.iter_mut().flat_map(|d| &mut d.partitions) {
            p.espace = p.montages.first().and_then(|m| Espace::de(m));
        }
        v
    })
    .await
    .map_err(|e| e.to_string())
}

/// Ce que le poste sait formater et redimensionner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capacites {
    /// Programme manquant, ou rien : le formatage est possible.
    pub formats: Vec<(Fs, Option<String>)>,
    pub retailles: HashMap<String, Retaille>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Releve {
    pub disques: Vec<Disque>,
    pub capacites: Capacites,
}

/// Les disques du poste et ce qu'on peut leur faire.
pub async fn lire() -> Result<Releve, String> {
    let c = connexion().await?;
    let disques = relire(&c).await?;
    let g = Proxy::new(&c, SERVICE, GESTIONNAIRE, I_GESTIONNAIRE)
        .await
        .map_err(erreur)?;
    let mut capacites = Capacites::default();
    for fs in Fs::TOUS {
        let r: zbus::Result<(bool, String)> = g.call("CanFormat", &(fs.code(),)).await;
        capacites.formats.push((
            fs,
            match r {
                Ok((true, _)) => None,
                Ok((false, m)) if !m.is_empty() => Some(m),
                _ => Some(format!("mkfs.{}", fs.code())),
            },
        ));
    }
    let genres: HashSet<&str> = disques
        .iter()
        .flat_map(|d| &d.partitions)
        .filter(|p| p.fichiers())
        .map(|p| p.genre.as_str())
        .collect();
    for genre in genres {
        let r: zbus::Result<(bool, u64, String)> = g.call("CanResize", &(genre,)).await;
        if let Ok((ok, drapeaux, manque)) = r {
            capacites.retailles.insert(
                genre.into(),
                Retaille {
                    drapeaux,
                    manque: (!ok).then_some(manque),
                },
            );
        }
    }
    Ok(Releve { disques, capacites })
}

/// Avertit à chaque changement des disques : branchement, montage, partition
/// créée ailleurs. S'arrête quand personne n'écoute plus, ou sans bus.
pub async fn suivre(avertir: tokio::sync::mpsc::Sender<()>) {
    let Ok(c) = Connection::system().await else {
        return;
    };
    let Ok(regle) = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(SERVICE)
        .and_then(|r| r.path_namespace(RACINE))
    else {
        return;
    };
    let Ok(mut signaux) = MessageStream::for_match_rule(regle.build(), &c, Some(64)).await else {
        return;
    };
    while signaux.next().await.is_some() {
        // Un formatage envoie une rafale de signaux.
        let calme = Duration::from_millis(250);
        while let Ok(Some(_)) = tokio::time::timeout(calme, signaux.next()).await {}
        if avertir.send(()).await.is_err() {
            return;
        }
    }
}

// --- Gestes ----------------------------------------------------------------

/// Le message d'UDisks2, sans le nom de l'erreur D-Bus.
fn erreur(e: zbus::Error) -> String {
    if let zbus::Error::MethodError(nom, detail, _) = &e {
        if nom.ends_with("NotAuthorizedDismissed") || nom.ends_with("NotAuthorized") {
            return tr("Authentification refusée ou annulée : rien n'a été fait.").into();
        }
        if nom.ends_with("DeviceBusy") {
            return tr(
                "Un programme se sert encore de ce volume : fermez ses fichiers, puis réessayez.",
            )
            .into();
        }
        if let Some(d) = detail.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
            return d.into();
        }
    }
    e.to_string()
}

struct Main<'a> {
    c: &'a Connection,
    objet: String,
}

impl Main<'_> {
    async fn appeler<B, R>(&self, interface: &str, methode: &str, corps: &B) -> Result<R, String>
    where
        B: zbus::export::serde::ser::Serialize + zbus::zvariant::DynamicType,
        R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        let p = Proxy::new(self.c, SERVICE, self.objet.as_str(), interface)
            .await
            .map_err(erreur)?;
        p.call_with_flags(methode, MethodFlags::AllowInteractiveAuth.into(), corps)
            .await
            .map_err(erreur)?
            .ok_or_else(|| tr("UDisks2 ne répond pas.").to_string())
    }

    async fn monter(&self) -> Result<PathBuf, String> {
        let p: String = self
            .appeler(I_FICHIERS, "Mount", &(Options::new(),))
            .await?;
        Ok(p.into())
    }

    /// Démonte `n` fois : un volume peut l'être à plusieurs endroits.
    async fn demonter(&self, n: usize) -> Result<(), String> {
        for _ in 0..n {
            let () = self
                .appeler(I_FICHIERS, "Unmount", &(Options::new(),))
                .await?;
        }
        Ok(())
    }

    async fn retailler_fichiers(&self, taille: u64) -> Result<(), String> {
        self.appeler(I_FICHIERS, "Resize", &(taille, Options::new()))
            .await
    }

    async fn retailler_partition(&self, taille: u64) -> Result<(), String> {
        self.appeler(I_PARTITION, "Resize", &(taille, Options::new()))
            .await
    }

    /// `resize2fs` et ses pareils exigent un système de fichiers contrôlé.
    async fn reparer(&self) -> Result<(), String> {
        let sain: bool = self
            .appeler(I_FICHIERS, "Repair", &(Options::new(),))
            .await?;
        if sain {
            Ok(())
        } else {
            Err(tr("Ce système de fichiers a des erreurs : rien n'a été redimensionné.").into())
        }
    }
}

fn options_format<'a>(fs: Fs, etiquette: &'a str) -> Options<'a> {
    let mut o = Options::from([("update-partition-type", Value::from(true))]);
    if !etiquette.is_empty() {
        o.insert("label", etiquette.into());
    }
    if fs.proprietaires() {
        o.insert("take-ownership", true.into());
    }
    o
}

/// Fait `g`, après avoir relu les disques et tout revérifié. Rend la phrase
/// à montrer.
pub async fn executer(g: Geste) -> Result<String, String> {
    let c = connexion().await?;
    let disques = relire(&c).await?;
    let vise = verifier(&disques, &g)?;
    let main = |cle: &Cle| Main {
        c: &c,
        objet: cle.objet.clone(),
    };
    match (&g, vise) {
        (Geste::Monter(cle), _) => {
            let ou = main(cle).monter().await?;
            Ok(hyprdesk_i18n::tr!("Monté dans {p}.", p = ou.display()))
        }
        (Geste::Demonter(cle), Vise::Partition(_, p)) => {
            main(cle).demonter(p.montages.len()).await?;
            Ok(tr("Volume démonté.").into())
        }
        (Geste::Renommer { cle, etiquette }, Vise::Partition(_, p)) => {
            let m = main(cle);
            // Les outils FAT et NTFS n'écrivent que sur un volume démonté.
            let en_place = p.genre.starts_with("ext") || p.genre == "btrfs";
            let demonter = p.montee() && !en_place;
            if demonter {
                m.demonter(p.montages.len()).await?;
            }
            let r: Result<(), String> = m
                .appeler(
                    I_FICHIERS,
                    "SetLabel",
                    &(etiquette.as_str(), Options::new()),
                )
                .await;
            if demonter {
                m.monter().await?;
            }
            r.map(|()| tr("Volume renommé.").into())
        }
        (Geste::Formater { cle, fs, etiquette }, Vise::Partition(d, p)) => {
            let m = main(cle);
            m.demonter(p.montages.len()).await?;
            let mut o = options_format(*fs, etiquette);
            if d.entier {
                o.remove("update-partition-type");
            }
            let () = m.appeler(I_BLOC, "Format", &(fs.code(), o)).await?;
            Ok(hyprdesk_i18n::tr!(
                "« {nom} » formaté en {fs}.",
                nom = p.titre(),
                fs = fs.nom()
            ))
        }
        (
            Geste::Creer {
                disque,
                libre,
                taille,
                fs,
                etiquette,
            },
            _,
        ) => {
            // Tout le trou : UDisks2 aligne lui-même sur sa fin.
            let _: OwnedObjectPath = main(disque)
                .appeler(
                    I_TABLE,
                    "CreatePartitionAndFormat",
                    &(
                        libre.debut,
                        *taille,
                        "",
                        "",
                        Options::new(),
                        fs.code(),
                        options_format(*fs, etiquette),
                    ),
                )
                .await?;
            Ok(tr("Partition créée.").into())
        }
        (Geste::Supprimer(cle), Vise::Partition(_, p)) => {
            let m = main(cle);
            m.demonter(p.montages.len()).await?;
            let () = m.appeler(I_PARTITION, "Delete", &(Options::new(),)).await?;
            Ok(hyprdesk_i18n::tr!("« {nom} » supprimée.", nom = p.titre()))
        }
        (Geste::Redimensionner { cle, taille }, Vise::Partition(_, p)) => {
            retailler(&c, &main(cle), p, *taille).await
        }
        (Geste::Table { disque, table }, Vise::Disque(d)) => {
            for p in d.partitions.iter().filter(|p| p.montee()) {
                main(&p.cle).demonter(p.montages.len()).await?;
            }
            let () = main(disque)
                .appeler(I_BLOC, "Format", &(table.code(), Options::new()))
                .await?;
            Ok(hyprdesk_i18n::tr!(
                "Nouvelle table {t} : le disque est vide.",
                t = table.nom()
            ))
        }
        (Geste::Ejecter(_), Vise::Disque(d)) => {
            for p in d.partitions.iter().filter(|p| p.montee()) {
                main(&p.cle).demonter(p.montages.len()).await?;
            }
            if let Some(l) = &d.lecteur {
                let m = Main {
                    c: &c,
                    objet: l.clone(),
                };
                let () = m.appeler(I_LECTEUR, "PowerOff", &(Options::new(),)).await?;
            }
            Ok(tr("Démonté : on peut le débrancher.").into())
        }
        _ => Err(tr("Ce disque a changé depuis : rien n'a été fait.").into()),
    }
}

/// Le système de fichiers ne dépasse jamais la partition : il rétrécit avant
/// elle et grandit après.
async fn retailler(
    c: &Connection,
    m: &Main<'_>,
    p: &Partition,
    taille: u64,
) -> Result<String, String> {
    let agrandir = taille > p.taille();
    let fait = || tr("Partition redimensionnée.").to_string();
    if p.genre.is_empty() && agrandir {
        return m.retailler_partition(taille).await.map(|()| fait());
    }
    let g = Proxy::new(c, SERVICE, GESTIONNAIRE, I_GESTIONNAIRE)
        .await
        .map_err(erreur)?;
    let (ok, drapeaux, manque): (bool, u64, String) = g
        .call("CanResize", &(p.genre.as_str(),))
        .await
        .map_err(erreur)?;
    let r = Retaille {
        drapeaux,
        manque: (!ok).then_some(manque),
    };
    let Some(etat) = r.etat(agrandir, p.montee()) else {
        return Err(match r.manque {
            Some(m) => hyprdesk_i18n::tr!("Il manque « {m} » pour redimensionner.", m = m),
            None => tr("Ce système de fichiers ne change pas de taille dans ce sens.").into(),
        });
    };
    if etat == Etat::Demonte && p.montee() {
        m.demonter(p.montages.len()).await?;
    }
    if etat == Etat::Monte && !p.montee() {
        m.monter().await?;
    }
    let travail = async {
        if etat == Etat::Demonte {
            m.reparer().await?;
        }
        if agrandir {
            m.retailler_partition(taille).await?;
        } else {
            // Un peu plus court que la partition, dont la fin est alignée
            // par UDisks2 ; il reprend toute la place ensuite.
            m.retailler_fichiers(taille.saturating_sub(4 * MIO)).await?;
            m.retailler_partition(taille).await?;
        }
        m.retailler_fichiers(0).await
    };
    let r = travail.await;
    // Il retrouve l'état où il était, réussite ou non.
    let retour = match (etat, p.montee()) {
        (Etat::Demonte, true) => m.monter().await.map(|_| ()),
        (Etat::Monte, false) => m.demonter(1).await,
        _ => Ok(()),
    };
    r?;
    retour?;
    Ok(fait())
}
