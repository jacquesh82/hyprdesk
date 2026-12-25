//! Disques, partitions et garde-fous, sans rien lire ni modifier.

use std::path::{Path, PathBuf};

use hyprdesk_i18n::tr;

use crate::espace::Espace;

pub const MIO: u64 = 1024 * 1024;
/// Un trou plus petit ne sert à rien : alignement, fin de table.
const TROU_MIN: u64 = 8 * MIO;
/// La plus petite partition proposée.
pub const PARTITION_MIN: u64 = 16 * MIO;

/// De quoi reconnaître un périphérique au moment d'agir : le noyau peut
/// redonner `/dev/sdb1` à une autre clé.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cle {
    /// Objet UDisks2.
    pub objet: String,
    /// Identité du matériel (`by-id-…`).
    pub id: String,
    /// Identité du système de fichiers.
    pub uuid: String,
    pub decalage: u64,
    pub taille: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    Gpt,
    Mbr,
}

impl Table {
    pub const TOUTES: [Self; 2] = [Self::Gpt, Self::Mbr];

    /// Le nom que lui donne UDisks2.
    pub fn code(self) -> &'static str {
        match self {
            Self::Gpt => "gpt",
            Self::Mbr => "dos",
        }
    }

    pub fn nom(self) -> &'static str {
        match self {
            Self::Gpt => "GPT",
            Self::Mbr => "MBR",
        }
    }

    pub fn de(code: &str) -> Option<Self> {
        Self::TOUTES.into_iter().find(|t| t.code() == code)
    }
}

/// Les systèmes de fichiers proposés au formatage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fs {
    Ext4,
    Btrfs,
    Xfs,
    Exfat,
    Fat32,
    Ntfs,
}

impl Fs {
    pub const TOUS: [Self; 6] = [
        Self::Ext4,
        Self::Btrfs,
        Self::Xfs,
        Self::Exfat,
        Self::Fat32,
        Self::Ntfs,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Ext4 => "ext4",
            Self::Btrfs => "btrfs",
            Self::Xfs => "xfs",
            Self::Exfat => "exfat",
            Self::Fat32 => "vfat",
            Self::Ntfs => "ntfs",
        }
    }

    pub fn nom(self) -> &'static str {
        match self {
            Self::Ext4 => "ext4",
            Self::Btrfs => "Btrfs",
            Self::Xfs => "XFS",
            Self::Exfat => "exFAT",
            Self::Fat32 => "FAT32",
            Self::Ntfs => "NTFS",
        }
    }

    /// À quoi il convient.
    pub fn usage(self) -> &'static str {
        match self {
            Self::Ext4 => tr("Disque utilisé sous Linux : le choix courant."),
            Self::Btrfs => tr("Linux, avec instantanés et compression."),
            Self::Xfs => tr("Linux, gros fichiers. Ne peut pas être réduit."),
            Self::Exfat => tr("Clés et disques partagés avec Windows et macOS."),
            Self::Fat32 => tr("Appareils anciens. Fichiers de 4 Go au plus."),
            Self::Ntfs => tr("Disque partagé avec Windows."),
        }
    }

    /// Il a des propriétaires de fichiers : la racine revient à qui formate.
    pub fn proprietaires(self) -> bool {
        matches!(self, Self::Ext4 | Self::Btrfs | Self::Xfs)
    }

    /// L'étiquette `e` lui convient ; sinon, pourquoi.
    pub fn etiquette(self, e: &str) -> Result<(), String> {
        etiquette_valide(self.code(), e)
    }

    /// Il peut tenir sur `taille` octets ; sinon, pourquoi.
    pub fn convient(self, taille: u64) -> Result<(), String> {
        let (min, max) = match self {
            Self::Btrfs => (128 * MIO, u64::MAX),
            Self::Xfs => (300 * MIO, u64::MAX),
            Self::Fat32 => (33 * MIO, 2 * 1024 * 1024 * MIO),
            _ => (PARTITION_MIN, u64::MAX),
        };
        if taille < min {
            Err(hyprdesk_i18n::tr!(
                "{fs} demande au moins {n} Mo.",
                fs = self.nom(),
                n = min / MIO
            ))
        } else if taille > max {
            Err(hyprdesk_i18n::tr!("{fs} s'arrête à 2 To.", fs = self.nom()))
        } else {
            Ok(())
        }
    }
}

/// Longueur et caractères d'une étiquette pour le système de fichiers `code`.
pub fn etiquette_valide(code: &str, e: &str) -> Result<(), String> {
    let (longueur, max) = match code {
        "ext2" | "ext3" | "ext4" => (e.len(), 16),
        "xfs" => (e.len(), 12),
        "btrfs" => (e.len(), 255),
        "vfat" => (e.chars().count(), 11),
        "exfat" => (e.encode_utf16().count(), 11),
        "ntfs" => (e.encode_utf16().count(), 32),
        _ => (e.len(), 16),
    };
    if longueur > max {
        return Err(hyprdesk_i18n::tr!(
            "Nom trop long : {n} caractères au plus.",
            n = max
        ));
    }
    let interdit = |c: char| {
        c.is_control()
            || c == '/'
            || (code == "xfs" && c == ' ')
            || (code == "vfat" && (!c.is_ascii() || r#"*?.,;:\|+=<>[]""#.contains(c)))
    };
    match e.chars().find(|c| interdit(*c)) {
        Some(c) => Err(hyprdesk_i18n::tr!(
            "Caractère refusé dans le nom : « {c} ».",
            c = c.escape_default().to_string()
        )),
        None => Ok(()),
    }
}

/// Comment un système de fichiers change de taille : les drapeaux de
/// `CanResize`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Retaille {
    pub drapeaux: u64,
    /// Le programme qui manque.
    pub manque: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Etat {
    Monte,
    Demonte,
}

impl Retaille {
    /// L'état où le geste est possible, le même qu'à présent si l'on peut.
    pub fn etat(&self, agrandir: bool, monte: bool) -> Option<Etat> {
        if self.manque.is_some() {
            return None;
        }
        let (hors, en) = if agrandir {
            (1 << 2, 1 << 4)
        } else {
            (1 << 1, 1 << 3)
        };
        match (self.drapeaux & hors != 0, self.drapeaux & en != 0) {
            (_, true) if monte => Some(Etat::Monte),
            (true, _) => Some(Etat::Demonte),
            (false, true) => Some(Etat::Monte),
            (false, false) => None,
        }
    }
}

/// Une partition, ou le système de fichiers posé sur un disque sans table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    pub cle: Cle,
    /// Nom du noyau (`sda1`).
    pub nom: String,
    pub appareil: PathBuf,
    pub numero: u32,
    /// Ce qu'elle contient (`ext4`, `crypto_LUKS`…), vide si rien.
    pub genre: String,
    pub etiquette: String,
    pub montages: Vec<PathBuf>,
    pub espace: Option<Espace>,
    /// Elle porte le système en cours.
    pub systeme: bool,
    /// Autre chose s'en sert : volume chiffré ouvert, LVM, RAID.
    pub occupee: bool,
    /// Citée dans `/etc/fstab` ou `/etc/crypttab`.
    pub declaree: bool,
    /// Partition étendue (MBR), et partition logique posée dedans.
    pub etendue: bool,
    pub logique: bool,
}

impl Partition {
    pub fn debut(&self) -> u64 {
        self.cle.decalage
    }

    pub fn taille(&self) -> u64 {
        self.cle.taille
    }

    pub fn fin(&self) -> u64 {
        self.debut().saturating_add(self.taille())
    }

    pub fn montee(&self) -> bool {
        !self.montages.is_empty()
    }

    /// L'étiquette, sinon le nom du noyau.
    pub fn titre(&self) -> &str {
        if self.etiquette.trim().is_empty() {
            &self.nom
        } else {
            &self.etiquette
        }
    }

    /// Un système de fichiers, qu'on monte et qu'on étiquette.
    pub fn fichiers(&self) -> bool {
        !matches!(
            self.genre.as_str(),
            "" | "swap" | "crypto_LUKS" | "LVM2_member" | "linux_raid_member" | "zfs_member"
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disque {
    pub cle: Cle,
    pub nom: String,
    pub appareil: PathBuf,
    pub modele: String,
    pub table: Option<Table>,
    /// Une table que ce panneau ne sait pas lire.
    pub table_inconnue: bool,
    pub amovible: bool,
    pub lecture_seule: bool,
    /// Objet UDisks2 du lecteur, quand on peut le mettre hors tension.
    pub lecteur: Option<String>,
    /// Triées par position.
    pub partitions: Vec<Partition>,
    /// Un système de fichiers posé sur le disque, sans table.
    pub entier: bool,
}

/// Un morceau de disque, dans l'ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment {
    Partition(usize),
    Libre(Libre),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Libre {
    pub debut: u64,
    pub taille: u64,
    /// Dans la partition étendue.
    pub logique: bool,
}

/// Pourquoi un geste est refusé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refus {
    Systeme,
    LectureSeule,
    Occupee,
    TableInconnue,
    Etendue,
    Primaires,
}

impl Refus {
    pub fn texte(self) -> &'static str {
        match self {
            Self::Systeme => tr(
                "Ce disque porte le système en cours : il n'est pas modifiable d'ici. Démarrez sur une clé pour le changer.",
            ),
            Self::LectureSeule => tr("Ce disque est en lecture seule."),
            Self::Occupee => tr("Un volume chiffré, LVM ou RAID s'en sert : fermez-le d'abord."),
            Self::TableInconnue => tr("Table de partitions non prise en charge."),
            Self::Etendue => {
                tr("La partition étendue contient des partitions : supprimez-les d'abord.")
            }
            Self::Primaires => tr("Une table MBR s'arrête à quatre partitions principales."),
        }
    }
}

impl Disque {
    pub fn taille(&self) -> u64 {
        self.cle.taille
    }

    pub fn titre(&self) -> &str {
        if self.modele.is_empty() {
            &self.nom
        } else {
            &self.modele
        }
    }

    pub fn systeme(&self) -> bool {
        self.partitions.iter().any(|p| p.systeme)
    }

    /// Partitions et trous, de gauche à droite. La partition étendue
    /// s'efface derrière ce qu'elle contient.
    pub fn segments(&self) -> Vec<Segment> {
        if self.entier {
            return vec![Segment::Partition(0)];
        }
        if self.table.is_none() {
            return Vec::new();
        }
        let mut v = Vec::new();
        self.remplir(MIO, self.taille().saturating_sub(MIO), false, &mut v);
        v
    }

    fn remplir(&self, debut: u64, fin: u64, logique: bool, v: &mut Vec<Segment>) {
        let trou = |de: u64, a: u64, v: &mut Vec<Segment>| {
            // Chaque partition logique est précédée de sa propre table.
            let de = if logique { de + MIO } else { de }.next_multiple_of(MIO);
            let a = a / MIO * MIO;
            if a.saturating_sub(de) >= TROU_MIN {
                v.push(Segment::Libre(Libre {
                    debut: de,
                    taille: a - de,
                    logique,
                }));
            }
        };
        let mut ici = debut;
        for (i, p) in self.partitions.iter().enumerate() {
            if p.logique != logique {
                continue;
            }
            trou(ici, p.debut(), v);
            if p.etendue {
                self.remplir(p.debut(), p.fin(), true, v);
            } else {
                v.push(Segment::Partition(i));
            }
            ici = ici.max(p.fin());
        }
        trou(ici, fin, v);
    }

    pub fn partition(&self, objet: &str) -> Option<&Partition> {
        self.partitions.iter().find(|p| p.cle.objet == objet)
    }

    /// Le disque accepte-t-il qu'on touche à ses partitions ?
    fn intouchable(&self) -> Option<Refus> {
        if self.systeme() {
            Some(Refus::Systeme)
        } else if self.lecture_seule {
            Some(Refus::LectureSeule)
        } else {
            None
        }
    }

    /// Formater, supprimer, renommer ou redimensionner `p`.
    pub fn refus_partition(&self, p: &Partition) -> Option<Refus> {
        self.intouchable().or(if p.occupee {
            Some(Refus::Occupee)
        } else if self.table_inconnue {
            Some(Refus::TableInconnue)
        } else if p.etendue && self.partitions.iter().any(|p| p.logique) {
            Some(Refus::Etendue)
        } else {
            None
        })
    }

    /// Créer une partition dans `l`.
    pub fn refus_creation(&self, l: &Libre) -> Option<Refus> {
        self.intouchable().or(if self.table.is_none() {
            Some(Refus::TableInconnue)
        } else if self.table == Some(Table::Mbr)
            && !l.logique
            && self.partitions.iter().filter(|p| !p.logique).count() >= 4
        {
            Some(Refus::Primaires)
        } else {
            None
        })
    }

    /// Refaire la table : tout le disque est effacé.
    pub fn refus_table(&self) -> Option<Refus> {
        self.intouchable().or(self
            .partitions
            .iter()
            .any(|p| p.occupee)
            .then_some(Refus::Occupee))
    }

    /// La plus grande taille de `p` : jusqu'à la partition suivante.
    pub fn taille_max(&self, p: &Partition) -> u64 {
        let borne = if p.logique {
            self.partitions
                .iter()
                .find(|e| e.etendue)
                .map_or(p.fin(), Partition::fin)
        } else {
            self.taille().saturating_sub(MIO)
        };
        let suivante = self
            .partitions
            .iter()
            .filter(|s| s.logique == p.logique && s.debut() >= p.fin())
            // La table d'une partition logique la précède.
            .map(|s| s.debut() - if p.logique { MIO.min(s.debut()) } else { 0 })
            .min()
            .unwrap_or(borne);
        let max = suivante.min(borne).saturating_sub(p.debut()) / MIO * MIO;
        max.max(p.taille())
    }

    /// La plus petite : ce qui est occupé, et un dixième de marge.
    pub fn taille_min(&self, p: &Partition) -> u64 {
        let pris = p.espace.map_or(0, |e| e.occupe);
        (pris + pris / 10 + 64 * MIO)
            .next_multiple_of(MIO)
            .max(PARTITION_MIN)
            .min(p.taille())
    }
}

/// Où un utilisateur monte un disque de données, par opposition aux points
/// de montage du système.
pub fn montage_utilisateur(p: &Path) -> bool {
    ["/media", "/run/media", "/mnt"]
        .iter()
        .any(|r| p.starts_with(r) && p != Path::new(r))
}

/// Un geste, tel qu'il a été confirmé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Geste {
    Monter(Cle),
    Demonter(Cle),
    Renommer {
        cle: Cle,
        etiquette: String,
    },
    Formater {
        cle: Cle,
        fs: Fs,
        etiquette: String,
    },
    Creer {
        disque: Cle,
        libre: Libre,
        taille: u64,
        fs: Fs,
        etiquette: String,
    },
    Supprimer(Cle),
    Redimensionner {
        cle: Cle,
        taille: u64,
    },
    Table {
        disque: Cle,
        table: Table,
    },
    /// Démonter tout, puis mettre hors tension.
    Ejecter(Cle),
}

impl Geste {
    /// Il efface des données.
    pub fn destructeur(&self) -> bool {
        matches!(
            self,
            Self::Formater { .. } | Self::Supprimer(_) | Self::Table { .. }
        )
    }
}

/// Ce qu'un geste vise, retrouvé dans l'état présent des disques.
#[derive(Debug)]
pub enum Vise<'a> {
    Partition(&'a Disque, &'a Partition),
    Disque(&'a Disque),
}

/// Retrouve la cible de `g` et revérifie tout, juste avant d'agir : le
/// disque a pu être débranché, remplacé ou monté ailleurs entre-temps.
pub fn verifier<'a>(disques: &'a [Disque], g: &Geste) -> Result<Vise<'a>, String> {
    let change = || tr("Ce disque a changé depuis : rien n'a été fait.").to_string();
    let partition = |cle: &Cle| {
        disques
            .iter()
            .find_map(|d| Some((d, d.partitions.iter().find(|p| p.cle == *cle)?)))
            .ok_or_else(change)
    };
    let disque = |cle: &Cle| disques.iter().find(|d| d.cle == *cle).ok_or_else(change);
    let dire = |r: Option<Refus>| r.map_or(Ok(()), |r| Err(r.texte().to_string()));
    match g {
        Geste::Monter(c) => partition(c).map(|(d, p)| Vise::Partition(d, p)),
        Geste::Demonter(c) => {
            let (d, p) = partition(c)?;
            dire(p.systeme.then_some(Refus::Systeme))?;
            Ok(Vise::Partition(d, p))
        }
        Geste::Renommer { cle, etiquette } => {
            let (d, p) = partition(cle)?;
            dire(d.refus_partition(p))?;
            etiquette_valide(&p.genre, etiquette)?;
            Ok(Vise::Partition(d, p))
        }
        Geste::Formater { cle, fs, etiquette } => {
            let (d, p) = partition(cle)?;
            dire(d.refus_partition(p))?;
            if p.etendue {
                return Err(Refus::Etendue.texte().into());
            }
            fs.convient(p.taille())?;
            fs.etiquette(etiquette)?;
            Ok(Vise::Partition(d, p))
        }
        Geste::Supprimer(c) => {
            let (d, p) = partition(c)?;
            dire(d.refus_partition(p))?;
            if d.entier {
                return Err(Refus::TableInconnue.texte().into());
            }
            Ok(Vise::Partition(d, p))
        }
        Geste::Redimensionner { cle, taille } => {
            let (d, p) = partition(cle)?;
            dire(d.refus_partition(p))?;
            if d.entier || p.etendue || *taille < d.taille_min(p) || *taille > d.taille_max(p) {
                return Err(tr("Taille impossible pour cette partition.").into());
            }
            if *taille < p.taille() && p.espace.is_none() {
                return Err(tr(
                    "Montez cette partition pour la réduire : la place occupée doit être connue.",
                )
                .into());
            }
            Ok(Vise::Partition(d, p))
        }
        Geste::Creer {
            disque: c,
            libre,
            taille,
            fs,
            etiquette,
        } => {
            let d = disque(c)?;
            // Le trou doit être encore là, tel quel.
            if !d.segments().contains(&Segment::Libre(*libre)) {
                return Err(change());
            }
            dire(d.refus_creation(libre))?;
            if *taille < PARTITION_MIN || *taille > libre.taille {
                return Err(tr("Taille impossible pour cette partition.").into());
            }
            fs.convient(*taille)?;
            fs.etiquette(etiquette)?;
            Ok(Vise::Disque(d))
        }
        Geste::Table { disque: c, .. } => {
            let d = disque(c)?;
            dire(d.refus_table())?;
            Ok(Vise::Disque(d))
        }
        Geste::Ejecter(c) => {
            let d = disque(c)?;
            dire(d.systeme().then_some(Refus::Systeme))?;
            Ok(Vise::Disque(d))
        }
    }
}

#[cfg(test)]
pub(crate) mod essais {
    use super::*;

    const GIO: u64 = 1024 * MIO;

    pub fn cle(nom: &str, decalage: u64, taille: u64) -> Cle {
        Cle {
            objet: format!("/org/freedesktop/UDisks2/block_devices/{nom}"),
            id: format!("by-id-{nom}"),
            uuid: String::new(),
            decalage,
            taille,
        }
    }

    pub fn partition(nom: &str, debut: u64, taille: u64) -> Partition {
        Partition {
            cle: cle(nom, debut, taille),
            nom: nom.into(),
            appareil: format!("/dev/{nom}").into(),
            numero: 1,
            genre: "ext4".into(),
            etiquette: String::new(),
            montages: Vec::new(),
            espace: None,
            systeme: false,
            occupee: false,
            declaree: false,
            etendue: false,
            logique: false,
        }
    }

    pub fn disque(partitions: Vec<Partition>) -> Disque {
        Disque {
            cle: cle("sdx", 0, 100 * GIO),
            nom: "sdx".into(),
            appareil: "/dev/sdx".into(),
            modele: "Essai".into(),
            table: Some(Table::Gpt),
            table_inconnue: false,
            amovible: true,
            lecture_seule: false,
            lecteur: None,
            partitions,
            entier: false,
        }
    }

    #[test]
    fn trous_entre_les_partitions() {
        let d = disque(vec![
            partition("sdx1", MIO, 10 * GIO),
            partition("sdx2", 20 * GIO, 10 * GIO),
        ]);
        let s = d.segments();
        assert_eq!(s.len(), 4);
        let Segment::Libre(l) = s[1] else { panic!() };
        assert_eq!((l.debut, l.debut + l.taille), (10 * GIO + MIO, 20 * GIO));
        let Segment::Libre(f) = s[3] else { panic!() };
        assert_eq!(
            f.debut + f.taille,
            100 * GIO - MIO,
            "fin de table GPT gardée"
        );
        assert_eq!(d.taille_max(&d.partitions[0]), 20 * GIO - MIO);
        assert_eq!(d.taille_max(&d.partitions[1]), 80 * GIO - MIO);
        // Sans table : rien à découper.
        let mut nu = disque(Vec::new());
        assert_eq!(nu.segments().len(), 1);
        nu.table = None;
        assert!(nu.segments().is_empty());
    }

    #[test]
    fn partition_etendue() {
        let mut e = partition("sdx2", 10 * GIO, 50 * GIO);
        e.etendue = true;
        let mut l = partition("sdx5", 10 * GIO + MIO, 10 * GIO);
        l.logique = true;
        let mut d = disque(vec![partition("sdx1", MIO, 10 * GIO - MIO), e, l]);
        d.table = Some(Table::Mbr);
        let s = d.segments();
        assert_eq!(s[..2], [Segment::Partition(0), Segment::Partition(2)]);
        assert!(matches!(s[2], Segment::Libre(l) if l.logique && l.debut + l.taille <= 60 * GIO));
        assert!(matches!(s[3], Segment::Libre(l) if !l.logique && l.debut == 60 * GIO));
        assert_eq!(d.refus_partition(&d.partitions[1]), Some(Refus::Etendue));
        assert!(d.taille_max(&d.partitions[2]) <= 50 * GIO);
    }

    /// Rien de ce qui efface ou déplace ne passe sur le disque du système,
    /// un volume occupé ou une cible qui a changé.
    #[test]
    fn garde_fous() {
        let mut p = partition("sdx1", MIO, 10 * GIO);
        p.espace = Some(Espace::default());
        let libre = disque(vec![p.clone()]);
        let Segment::Libre(l) = libre.segments()[1] else {
            panic!()
        };
        let gestes = |d: &Disque, p: &Partition| {
            [
                Geste::Formater {
                    cle: p.cle.clone(),
                    fs: Fs::Ext4,
                    etiquette: "a".into(),
                },
                Geste::Supprimer(p.cle.clone()),
                Geste::Redimensionner {
                    cle: p.cle.clone(),
                    taille: 5 * GIO,
                },
                Geste::Renommer {
                    cle: p.cle.clone(),
                    etiquette: "b".into(),
                },
                Geste::Creer {
                    disque: d.cle.clone(),
                    libre: l,
                    taille: GIO,
                    fs: Fs::Exfat,
                    etiquette: String::new(),
                },
                Geste::Table {
                    disque: d.cle.clone(),
                    table: Table::Gpt,
                },
            ]
        };
        for g in gestes(&libre, &p) {
            assert!(verifier(std::slice::from_ref(&libre), &g).is_ok(), "{g:?}");
        }
        // Une seule partition du système protège tout le disque.
        let mut racine = partition("sdx2", 90 * GIO, GIO);
        racine.systeme = true;
        let mut systeme = libre.clone();
        systeme.partitions.push(racine);
        for g in gestes(&systeme, &p) {
            assert!(
                verifier(std::slice::from_ref(&systeme), &g).is_err(),
                "{g:?}"
            );
        }
        assert!(
            verifier(
                std::slice::from_ref(&systeme),
                &Geste::Ejecter(systeme.cle.clone())
            )
            .is_err()
        );
        let mut seule = libre.clone();
        seule.lecture_seule = true;
        for g in gestes(&seule, &p) {
            assert!(verifier(std::slice::from_ref(&seule), &g).is_err(), "{g:?}");
        }
        let mut occupe = libre.clone();
        occupe.partitions[0].occupee = true;
        for g in gestes(&occupe, &p) {
            let creation = matches!(g, Geste::Creer { .. });
            assert_eq!(
                verifier(std::slice::from_ref(&occupe), &g).is_ok(),
                creation,
                "{g:?}"
            );
        }
        // Même nom de périphérique, autre système de fichiers ou autre disque.
        let mut autre = libre.clone();
        autre.partitions[0].cle.uuid = "autre".into();
        autre.cle.id = "autre".into();
        for g in gestes(&libre, &p) {
            assert!(verifier(std::slice::from_ref(&autre), &g).is_err(), "{g:?}");
        }
        assert!(verifier(&[], &Geste::Monter(p.cle.clone())).is_err());
    }

    #[test]
    fn tailles_et_primaires() {
        let mut p = partition("sdx1", MIO, 10 * GIO);
        p.espace = Some(Espace {
            total: 10 * GIO,
            occupe: 6 * GIO,
            libre: 4 * GIO,
        });
        let mut d = disque(vec![p.clone()]);
        assert!(d.taille_min(&p) > 6 * GIO && d.taille_min(&p) < 7 * GIO);
        let r = |t| Geste::Redimensionner {
            cle: p.cle.clone(),
            taille: t,
        };
        assert!(
            verifier(std::slice::from_ref(&d), &r(5 * GIO)).is_err(),
            "les données ne tiennent plus"
        );
        assert!(verifier(std::slice::from_ref(&d), &r(200 * GIO)).is_err());
        assert!(verifier(std::slice::from_ref(&d), &r(50 * GIO)).is_ok());
        d.partitions[0].espace = None;
        assert!(
            verifier(std::slice::from_ref(&d), &r(5 * GIO)).is_err(),
            "occupation inconnue"
        );
        d.table = Some(Table::Mbr);
        for i in 2..=4 {
            d.partitions
                .push(partition(&format!("sdx{i}"), i * 10 * GIO, GIO));
        }
        let Some(Segment::Libre(l)) = d.segments().last().copied() else {
            panic!()
        };
        assert_eq!(d.refus_creation(&l), Some(Refus::Primaires));
    }

    #[test]
    fn etiquettes() {
        assert!(Fs::Ext4.etiquette("Sauvegardes").is_ok());
        assert!(
            Fs::Ext4.etiquette("é".repeat(9).as_str()).is_err(),
            "en octets"
        );
        assert!(Fs::Fat32.etiquette("CLE USB").is_ok());
        assert!(Fs::Fat32.etiquette("CLÉ").is_err());
        assert!(Fs::Exfat.etiquette("douze lettre").is_err());
        assert!(Fs::Ntfs.etiquette("a/b").is_err());
        assert!(Fs::Fat32.convient(3 * 1024 * GIO).is_err());
        assert!(Fs::Xfs.convient(100 * MIO).is_err());
    }

    #[test]
    fn retaille_selon_l_etat() {
        // Ce que répond UDisks2 pour ext4, Btrfs et FAT.
        let r = |drapeaux| Retaille {
            drapeaux,
            manque: None,
        };
        assert_eq!(r(22).etat(true, true), Some(Etat::Monte));
        assert_eq!(r(22).etat(false, true), Some(Etat::Demonte));
        assert_eq!(r(24).etat(false, false), Some(Etat::Monte));
        assert_eq!(r(6).etat(true, true), Some(Etat::Demonte));
        assert_eq!(r(20).etat(false, true), None, "XFS ne se réduit pas");
        let sans = Retaille {
            drapeaux: 22,
            manque: Some("resize2fs".into()),
        };
        assert_eq!(sans.etat(true, true), None);
    }
}
