//! Volumes du poste (MLG-467) : les disques et leurs partitions, lus par
//! `lsblk` (util-linux), montés ou non ; l'espace de ceux qui sont montés,
//! relu par `statvfs` ; monter, démonter et éjecter par `udisksctl`.
//!
//! Réglages → Stockage → Disques les montre ; le volet d'occupation part
//! du point de montage d'un volume.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Un disque et ses volumes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disque {
    /// Nom du noyau (`nvme0n1`, `sda`).
    pub name: String,
    /// Chemin du périphérique (`/dev/sda`).
    pub path: String,
    pub model: Option<String>,
    /// Taille en octets.
    pub size: u64,
    /// Liaison (`nvme`, `sata`, `usb`).
    pub transport: Option<String>,
    /// Branché à chaud (clé, disque USB) : éjectable.
    pub amovible: bool,
    pub volumes: Vec<Volume>,
}

/// Une partition (ou un disque sans table de partitions, ou un volume
/// déchiffré) qui porte un système de fichiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// Chemin du périphérique (`/dev/sdb2`).
    pub device: String,
    /// Nom du noyau (`sdb2`).
    pub name: String,
    pub label: Option<String>,
    pub fstype: Option<String>,
    /// Taille de la partition, en octets.
    pub size: u64,
    /// Points de montage, le principal d'abord (`/` puis `/home`, puis le
    /// plus court).
    pub mounts: Vec<String>,
    /// Espace du système de fichiers monté.
    pub espace: Option<Espace>,
}

/// L'espace d'un système de fichiers monté, comme `df`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Espace {
    pub total: u64,
    /// Occupé.
    pub used: u64,
    /// Disponible pour l'utilisateur (sans la réserve de root).
    pub avail: u64,
}

impl Espace {
    /// Part occupée, de 0 à 1 (occupé / (occupé + disponible), comme `df`).
    pub fn part(&self) -> f32 {
        let d = self.used + self.avail;
        if d == 0 {
            0.0
        } else {
            self.used as f32 / d as f32
        }
    }
}

/// Systèmes de fichiers qui en contiennent d'autres : montrés par leurs
/// enfants, jamais montés eux-mêmes.
const CONTENANTS: &[&str] = &[
    "crypto_LUKS",
    "LVM2_member",
    "linux_raid_member",
    "zfs_member",
];

impl Volume {
    /// Le point de montage principal.
    pub fn monté(&self) -> Option<&str> {
        self.mounts.first().map(String::as_str)
    }

    /// Espace d'échange.
    pub fn swap(&self) -> bool {
        self.fstype.as_deref() == Some("swap") || self.mounts.iter().any(|m| m == "[SWAP]")
    }

    /// Conteneur chiffré ou de volumes logiques, fermé.
    pub fn contenant(&self) -> bool {
        self.fstype
            .as_deref()
            .is_some_and(|f| CONTENANTS.contains(&f))
    }

    /// Nom montré : l'étiquette, le rôle d'un montage système (« Système »,
    /// « Dossiers personnels »…), sinon le nom du noyau.
    pub fn nom(&self) -> String {
        if let Some(l) = self.label.as_deref().filter(|l| !l.is_empty()) {
            return l.to_string();
        }
        let rôle = match self.monté() {
            Some("/") => Some("Système"),
            Some("/home") => Some("Dossiers personnels"),
            Some("/boot" | "/boot/efi" | "/efi") => Some("Démarrage"),
            _ if self.swap() => Some("Mémoire d'échange"),
            _ => None,
        };
        match rôle {
            Some(r) => crate::i18n::tr(r).to_string(),
            None => self.name.clone(),
        }
    }

    /// Monté par l'utilisateur (support amovible, `/run/media/<u>`,
    /// `/media`, `/mnt`) : `udisksctl unmount` s'y applique sans root.
    pub fn démontable(&self) -> bool {
        self.monté().is_some_and(|m| {
            m.starts_with("/run/media/") || m.starts_with("/media/") || m.starts_with("/mnt/")
        })
    }

    /// Un système de fichiers qu'on peut monter : non monté, ni échange ni
    /// conteneur.
    pub fn montable(&self) -> bool {
        self.mounts.is_empty() && self.fstype.is_some() && !self.swap() && !self.contenant()
    }
}

/// Un nombre de `lsblk -J -b` : nombre (util-linux ≥ 2.33) ou chaîne.
fn num(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn chaîne(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn vrai(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::String(s) => s == "1" || s == "true",
        Value::Number(n) => n.as_u64() == Some(1),
        _ => false,
    }
}

/// Points de montage d'un nœud : `mountpoints` (tableau, util-linux ≥
/// 2.37) ou `mountpoint` ; le principal d'abord.
fn montages(n: &Value) -> Vec<String> {
    let mut v: Vec<String> = match n.get("mountpoints") {
        Some(Value::Array(a)) => a.iter().filter_map(chaîne).collect(),
        _ => n.get("mountpoint").and_then(chaîne).into_iter().collect(),
    };
    v.dedup();
    let rang = |m: &str| match m {
        "/" => 0,
        "/home" => 1,
        _ => 2,
    };
    v.sort_by(|a, b| {
        rang(a)
            .cmp(&rang(b))
            .then(a.len().cmp(&b.len()))
            .then(a.cmp(b))
    });
    v
}

/// Les volumes sous un nœud (lui compris) : ceux qui portent un système
/// de fichiers ; un conteneur ouvert est remplacé par ce qu'il contient.
fn volumes_sous(n: &Value, out: &mut Vec<Volume>) {
    let enfants = n.get("children").and_then(Value::as_array);
    let fstype = n.get("fstype").and_then(chaîne);
    let contenant = fstype.as_deref().is_some_and(|f| CONTENANTS.contains(&f));
    let mounts = montages(n);
    let ouvert = contenant && enfants.is_some_and(|e| !e.is_empty());
    if (fstype.is_some() || !mounts.is_empty()) && !ouvert {
        out.push(Volume {
            device: n.get("path").and_then(chaîne).unwrap_or_default(),
            name: n.get("name").and_then(chaîne).unwrap_or_default(),
            label: n.get("label").and_then(chaîne),
            fstype,
            size: n.get("size").and_then(num).unwrap_or(0),
            mounts,
            espace: None,
        });
    }
    for e in enfants.into_iter().flatten() {
        volumes_sous(e, out);
    }
}

/// Colonnes demandées à `lsblk`.
pub const COLONNES: &str = "NAME,PATH,LABEL,SIZE,FSTYPE,MOUNTPOINTS,HOTPLUG,RM,TYPE,MODEL,TRAN";

/// Les disques d'une sortie `lsblk -J -b -o COLONNES` : périphériques
/// virtuels écartés (boucles non montées, zram, lecteurs vides), internes
/// d'abord.
pub fn parse_lsblk(json: &str) -> Result<Vec<Disque>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let Some(devs) = v.get("blockdevices").and_then(Value::as_array) else {
        return Err("lsblk : blockdevices absent".into());
    };
    let mut out = Vec::new();
    for d in devs {
        let name = d.get("name").and_then(chaîne).unwrap_or_default();
        let kind = d.get("type").and_then(chaîne).unwrap_or_default();
        let size = d.get("size").and_then(num).unwrap_or(0);
        let mut volumes = Vec::new();
        volumes_sous(d, &mut volumes);
        let virtuel = name.starts_with("zram") || name.starts_with("ram");
        if virtuel || size == 0 || (kind == "loop" && volumes.iter().all(|v| v.mounts.is_empty())) {
            continue;
        }
        out.push(Disque {
            path: d.get("path").and_then(chaîne).unwrap_or_default(),
            model: d.get("model").and_then(chaîne),
            size,
            transport: d.get("tran").and_then(chaîne),
            amovible: d.get("hotplug").is_some_and(vrai) || d.get("rm").is_some_and(vrai),
            volumes,
            name,
        });
    }
    out.sort_by(|a, b| a.amovible.cmp(&b.amovible).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// L'espace du système de fichiers monté en `path`.
pub fn espace(path: &Path) -> Option<Espace> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY : `c` est une chaîne C valide, `s` une structure à remplir.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let f = s.f_frsize as u64;
    let total = s.f_blocks as u64 * f;
    Some(Espace {
        total,
        used: total.saturating_sub(s.f_bfree as u64 * f),
        avail: s.f_bavail as u64 * f,
    })
}

/// Les disques du poste, l'espace des volumes montés relu.
pub fn lire() -> Result<Vec<Disque>, String> {
    let o = std::process::Command::new("lsblk")
        .args(["-J", "-b", "-o", COLONNES])
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                crate::i18n::tr("lsblk (util-linux) est introuvable.").to_string()
            } else {
                e.to_string()
            }
        })?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
    }
    let mut d = parse_lsblk(&String::from_utf8_lossy(&o.stdout))?;
    for v in d.iter_mut().flat_map(|d| d.volumes.iter_mut()) {
        if let Some(m) = v.monté().filter(|m| m.starts_with('/')) {
            v.espace = espace(Path::new(m));
        }
    }
    Ok(d)
}

/// `udisksctl <args>` : le compte rendu, ou l'erreur qu'il donne.
fn udisksctl(args: &[&str]) -> Result<String, String> {
    let o = std::process::Command::new("udisksctl")
        .args(args)
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                crate::i18n::tr("udisksctl (udisks2) est introuvable.").to_string()
            } else {
                e.to_string()
            }
        })?;
    let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
    if o.status.success() {
        Ok(out)
    } else {
        let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
        Err(if err.is_empty() { out } else { err })
    }
}

/// Monte `device` (dans `/run/media/<utilisateur>`) : le point de montage.
pub fn monter(device: &str) -> Result<PathBuf, String> {
    let out = udisksctl(&["mount", "-b", device])?;
    // « Mounted /dev/sdb2 at /run/media/u/T7 Shield »
    Ok(out
        .rsplit_once(" at ")
        .map(|(_, p)| PathBuf::from(p.trim().trim_end_matches('.')))
        .unwrap_or_default())
}

/// Démonte `device`.
pub fn démonter(device: &str) -> Result<(), String> {
    udisksctl(&["unmount", "-b", device]).map(|_| ())
}

/// Éjecte un disque amovible : ses volumes démontés, puis mis hors tension.
pub fn éjecter(disque: &Disque) -> Result<(), String> {
    for v in disque.volumes.iter().filter(|v| v.démontable()) {
        démonter(&v.device)?;
    }
    udisksctl(&["power-off", "-b", &disque.path]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LSBLK: &str = r#"{"blockdevices": [
      {"name":"sda","path":"/dev/sda","label":null,"size":16000900661248,"fstype":null,"mountpoints":[],"hotplug":false,"rm":false,"type":"disk","model":"ST16000NM000J","tran":"sata",
       "children":[
         {"name":"sda1","path":"/dev/sda1","label":"EXTERN16T","size":10000000876544,"fstype":"ext4","mountpoints":[],"hotplug":false,"rm":false,"type":"part","model":null,"tran":null},
         {"name":"sda2","path":"/dev/sda2","label":null,"size":6000897687552,"fstype":null,"mountpoints":[],"hotplug":false,"rm":false,"type":"part","model":null,"tran":null}
       ]},
      {"name":"sdb","path":"/dev/sdb","label":null,"size":4000787030016,"fstype":null,"mountpoints":[],"hotplug":true,"rm":false,"type":"disk","model":"PSSD T7 Shield","tran":"usb",
       "children":[
         {"name":"sdb2","path":"/dev/sdb2","label":"T7 Shield","size":4000769376256,"fstype":"exfat","mountpoints":["/run/media/u/T7 Shield"],"hotplug":true,"rm":false,"type":"part","model":null,"tran":null}
       ]},
      {"name":"zram0","path":"/dev/zram0","label":"zram0","size":4294967296,"fstype":"swap","mountpoints":["[SWAP]"],"hotplug":false,"rm":false,"type":"disk","model":null,"tran":null},
      {"name":"loop0","path":"/dev/loop0","label":null,"size":1000,"fstype":"squashfs","mountpoints":[],"hotplug":false,"rm":false,"type":"loop","model":null,"tran":null},
      {"name":"nvme1n1","path":"/dev/nvme1n1","label":null,"size":"2000398934016","fstype":null,"mountpoints":[null],"hotplug":"0","rm":"0","type":"disk","model":"Samsung SSD 990 PRO","tran":"nvme",
       "children":[
         {"name":"nvme1n1p1","path":"/dev/nvme1n1p1","label":null,"size":1073741824,"fstype":"vfat","mountpoints":["/boot"],"type":"part"},
         {"name":"nvme1n1p2","path":"/dev/nvme1n1p2","label":null,"size":1999324127232,"fstype":"btrfs","mountpoints":["/var/log","/home","/.snapshots","/"],"type":"part"},
         {"name":"nvme1n1p3","path":"/dev/nvme1n1p3","label":null,"size":100,"fstype":"crypto_LUKS","mountpoints":[],"type":"part",
          "children":[{"name":"luks-1","path":"/dev/mapper/luks-1","label":"Coffre","size":90,"fstype":"ext4","mountpoints":["/mnt/coffre"],"type":"crypt"}]},
         {"name":"nvme1n1p4","path":"/dev/nvme1n1p4","label":null,"size":100,"fstype":"crypto_LUKS","mountpoints":[],"type":"part"}
       ]}
    ]}"#;

    /// Disques : virtuels écartés, internes d'abord, amovibles ensuite ;
    /// volumes : ceux qui portent un système de fichiers, un conteneur
    /// ouvert remplacé par son contenu, le montage principal d'abord.
    #[test]
    fn disques_de_lsblk() {
        let d = parse_lsblk(LSBLK).unwrap();
        let noms: Vec<&str> = d.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(noms, ["nvme1n1", "sda", "sdb"]);
        assert!(d[2].amovible && !d[0].amovible && !d[1].amovible);
        assert_eq!(d[0].size, 2_000_398_934_016, "taille en chaîne relue");
        let v: Vec<&str> = d[0].volumes.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(v, ["nvme1n1p1", "nvme1n1p2", "luks-1", "nvme1n1p4"]);
        let racine = &d[0].volumes[1];
        assert_eq!(racine.mounts, ["/", "/home", "/var/log", "/.snapshots"]);
        assert_eq!(racine.monté(), Some("/"));
        assert!(!racine.démontable() && !racine.montable());
        assert!(d[0].volumes[3].contenant() && !d[0].volumes[3].montable());
        assert!(d[0].volumes[2].démontable());
        // La partition sans système de fichiers n'est pas un volume.
        assert_eq!(d[1].volumes.len(), 1);
        assert!(d[1].volumes[0].montable());
        assert_eq!(d[1].volumes[0].nom(), "EXTERN16T");
        assert!(d[2].volumes[0].démontable());
    }

    #[test]
    fn nom_d_un_volume() {
        let d = parse_lsblk(LSBLK).unwrap();
        assert_eq!(d[0].volumes[0].nom(), "Démarrage");
        assert_eq!(d[0].volumes[1].nom(), "Système");
        assert_eq!(d[0].volumes[3].nom(), "nvme1n1p4");
    }

    #[test]
    fn espace_de_la_racine() {
        let e = espace(Path::new("/")).unwrap();
        assert!(e.total > 0 && e.used <= e.total && e.avail <= e.total);
        assert!((0.0..=1.0).contains(&e.part()));
        assert!(espace(Path::new("/nexiste/pas")).is_none());
    }

    #[test]
    fn lsblk_illisible() {
        assert!(parse_lsblk("pas du json").is_err());
        assert!(parse_lsblk("{}").is_err());
        assert_eq!(parse_lsblk(r#"{"blockdevices":[]}"#).unwrap(), Vec::new());
    }
}
