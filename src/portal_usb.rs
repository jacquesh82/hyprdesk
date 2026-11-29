//! Portail Usb (FDO.36, MLG-433) : la logique de la carte qui demande avant
//! qu'une application ouvre un périphérique USB.
//!
//! `AcquireDevices` (xdg-desktop-portal 1.22, `org.freedesktop.impl.portal.Usb`
//! version 1) : le frontend a déjà trié les périphériques que l'application
//! peut voir (règles `enumerable-devices` de son bac à sable, refus rangés
//! dans la table `usb` du magasin) et passe, pour chacun, son identifiant de
//! portail, ses informations (`device-file`, `readable`, `writable`, une part
//! des propriétés udev : `ID_VENDOR_FROM_DATABASE`, `ID_MODEL_ENC`…) et ses
//! options d'accès (`writable`). L'implémentation, servie par le socle
//! `hyprdesk-portal` ([`crate::portal_usb_bus`]), montre la carte
//! ([`crate::portal_usb_carte`]) qui nomme le périphérique (fabricant,
//! produit) et l'application, et rend dans `devices` (`a(sa{sv})`) le
//! sous-ensemble accordé, avec `writable`. Le frontend ouvre alors lui-même
//! les nœuds (`O_RDONLY` ou `O_RDWR`) et remet les descripteurs à
//! l'application par `FinishAcquireDevices` : aucun descripteur ne passe par
//! hyprdesk.
//!
//! L'accord peut être retenu : la carte propose « Se souvenir de ce choix ».
//! Le frontend range un `yes` dans sa table `usb` après chaque accord, mais
//! ne s'en sert pas pour éviter la question ; hyprdesk range donc le sien à
//! part, dans la table [`TABLE_RETENUE`] du même magasin, sous la clé que
//! le frontend donne au périphérique (`usb:<fabricant>/<produit>/<série>`) :
//! `["yes", "ro"|"rw", <nom>]`. Une demande que ces accords couvrent tous
//! est accordée sans carte ; Réglages → Applications → Permissions des
//! applications les montre et les retire.
//!
//! Ce module ne parle pas au bus : il lit la demande, nomme les
//! périphériques, forme les résultats et les valeurs retenues, et dit la
//! taille de la carte.

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

/// Interface du portail servie par le socle.
pub const USB: &str = "org.freedesktop.impl.portal.Usb";
/// Version de l'interface : 1 (le fichier d'interface de 1.22 n'en déclare
/// pas d'autre).
pub const VERSION: u32 = 1;

/// Réponse « accordé » (tout ou partie des périphériques).
pub const ACCORDÉ: u32 = 0;
/// Réponse « refusé » : « Refuser », Échap, la fenêtre fermée.
pub const REFUSÉ: u32 = 1;
/// Réponse « autre » : la demande abandonnée (`Request.Close`, départ de
/// l'application), ou la carte impossible à montrer.
pub const AUTRE: u32 = 2;

/// Table du magasin de permissions où hyprdesk retient les accords donnés
/// avec « Se souvenir de ce choix ».
pub const TABLE_RETENUE: &str = "hyprdesk-usb";

/// Le nom le plus long montré (en caractères).
const NOM_MAX: usize = 80;

/// Un périphérique d'une demande.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Périphérique {
    /// L'identifiant que le frontend lui donne (rendu tel quel).
    pub id: String,
    /// Fabricant et produit, d'après udev (base de données, sinon ce que le
    /// périphérique annonce).
    pub fabricant: Option<String>,
    pub produit: Option<String>,
    /// `ID_VENDOR_ID`, `ID_MODEL_ID` (hexadécimal), `ID_SERIAL`.
    pub vid: Option<String>,
    pub pid: Option<String>,
    pub série: Option<String>,
    /// Le nœud sous `/dev` (`device-file`).
    pub fichier: Option<String>,
    /// L'application demande à écrire (`writable` de ses options).
    pub écriture: bool,
}

/// Une demande telle que le frontend la passe : identifiant, informations,
/// options d'accès.
pub type Demande = (
    String,
    HashMap<String, OwnedValue>,
    HashMap<String, OwnedValue>,
);

fn chaîne(d: &HashMap<String, OwnedValue>, k: &str) -> Option<String> {
    d.get(k)
        .and_then(|v| <&str>::try_from(v).ok())
        .map(str::to_string)
}

fn booléen(d: &HashMap<String, OwnedValue>, k: &str) -> bool {
    d.get(k)
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false)
}

/// Une valeur de udev en `_ENC` (`Linux\x207.3`) : les `\xHH` rendus, la
/// suite lue en UTF-8 (sinon remplacée).
pub fn décoder_enc(s: &str) -> String {
    let o = s.as_bytes();
    let mut b = Vec::with_capacity(o.len());
    let mut i = 0;
    while i < o.len() {
        if o[i] == b'\\'
            && i + 3 < o.len()
            && o[i + 1] == b'x'
            && let Ok(h) = std::str::from_utf8(&o[i + 2..i + 4])
            && let Ok(v) = u8::from_str_radix(h, 16)
        {
            b.push(v);
            i += 4;
            continue;
        }
        b.push(o[i]);
        i += 1;
    }
    String::from_utf8_lossy(&b).into_owned()
}

/// Un texte montrable : une ligne, sans caractère de contrôle, espaces
/// réduits, [`NOM_MAX`] caractères au plus ; `None` s'il ne reste rien.
fn propre(s: &str) -> Option<String> {
    let r: String = s
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|m| !m.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if r.is_empty() {
        return None;
    }
    if r.chars().count() <= NOM_MAX {
        return Some(r);
    }
    let coupée: String = r.chars().take(NOM_MAX - 1).collect();
    Some(format!("{}…", coupée.trim_end()))
}

/// Un identifiant hexadécimal de udev (`046d`), en minuscules ; `None`
/// s'il n'en est pas un.
fn hexa(s: Option<String>) -> Option<String> {
    let s = s?.trim().to_ascii_lowercase();
    (!s.is_empty() && s.len() <= 4 && s.chars().all(|c| c.is_ascii_hexdigit())).then_some(s)
}

/// Les périphériques d'une demande, dans son ordre.
pub fn lire(devices: &[Demande]) -> Vec<Périphérique> {
    devices
        .iter()
        .map(|(id, info, accès)| {
            let props: HashMap<String, OwnedValue> = info
                .get("properties")
                .and_then(|v| HashMap::<String, OwnedValue>::try_from(v.try_clone().ok()?).ok())
                .unwrap_or_default();
            let nommé = |base: &str, enc: &str| {
                chaîne(&props, base)
                    .and_then(|s| propre(&s))
                    .or_else(|| chaîne(&props, enc).and_then(|s| propre(&décoder_enc(&s))))
            };
            Périphérique {
                id: id.clone(),
                fabricant: nommé("ID_VENDOR_FROM_DATABASE", "ID_VENDOR_ENC"),
                produit: nommé("ID_MODEL_FROM_DATABASE", "ID_MODEL_ENC"),
                vid: hexa(chaîne(&props, "ID_VENDOR_ID")),
                pid: hexa(chaîne(&props, "ID_MODEL_ID")),
                série: chaîne(&props, "ID_SERIAL").filter(|s| !s.is_empty()),
                fichier: chaîne(info, "device-file").filter(|s| s.starts_with("/dev/")),
                écriture: booléen(accès, "writable"),
            }
        })
        .collect()
}

impl Périphérique {
    /// `1d6b:0002`, si udev les donne.
    pub fn ids(&self) -> Option<String> {
        Some(format!("{}:{}", self.vid.as_deref()?, self.pid.as_deref()?))
    }

    /// Le nom montré : « Fabricant Produit » (le fabricant omis si le
    /// produit le porte déjà), l'un des deux seul, sinon « Périphérique USB
    /// 1d6b:0002 ».
    pub fn nom(&self) -> String {
        match (self.fabricant.as_deref(), self.produit.as_deref()) {
            (Some(f), Some(p)) if p.to_lowercase().starts_with(&f.to_lowercase()) => p.to_string(),
            (Some(f), Some(p)) => format!("{f} {p}"),
            (None, Some(p)) => p.to_string(),
            (Some(f), None) => crate::tr!("Périphérique USB de {f}", f = f).to_string(),
            (None, None) => match self.ids() {
                Some(ids) => crate::tr!("Périphérique USB {ids}", ids = ids).to_string(),
                None => crate::i18n::tr("Périphérique USB inconnu").to_string(),
            },
        }
    }

    /// La clé du périphérique au magasin, la même que celle du frontend :
    /// `usb:<ID_VENDOR_ID>/<ID_MODEL_ID>/<ID_SERIAL>` (vide où udev ne dit
    /// rien).
    pub fn clé(&self) -> String {
        format!(
            "usb:{}/{}/{}",
            self.vid.as_deref().unwrap_or(""),
            self.pid.as_deref().unwrap_or(""),
            self.série.as_deref().unwrap_or("")
        )
    }

    /// Un périphérique qui se laisse retenir : udev en donne au moins le
    /// fabricant et le produit (sans eux, la clé désignerait n'importe
    /// quel périphérique).
    pub fn retenable(&self) -> bool {
        self.vid.is_some() && self.pid.is_some()
    }
}

/// Les valeurs rangées pour un accord retenu : `yes`, l'accès (`ro`
/// lecture seule, `rw` lecture et écriture) et le nom montré dans Réglages.
pub fn valeurs_retenues(p: &Périphérique) -> Vec<String> {
    vec![
        "yes".to_string(),
        if p.écriture { "rw" } else { "ro" }.to_string(),
        p.nom(),
    ]
}

/// Un accord retenu (`valeurs`) couvre-t-il cette demande ? Il faut un
/// `yes`, et `rw` si l'application demande à écrire.
pub fn couvre(valeurs: &[String], p: &Périphérique) -> bool {
    valeurs.first().map(String::as_str) == Some("yes")
        && (!p.écriture || valeurs.get(1).map(String::as_str) == Some("rw"))
}

/// Le libellé d'un accord retenu dans Réglages : son nom rangé, l'accès dit.
pub fn libellé_retenu(id: &str, valeurs: &[String]) -> String {
    let nom = valeurs
        .get(2)
        .and_then(|n| propre(n))
        .unwrap_or_else(|| id.trim_start_matches("usb:").to_string());
    if valeurs.get(1).map(String::as_str) == Some("rw") {
        crate::tr!("USB, {nom} (lecture et écriture)", nom = nom).to_string()
    } else {
        crate::tr!("USB, {nom} (lecture seule)", nom = nom).to_string()
    }
}

/// Les résultats d'un accord : `devices` (`a(sa{sv})`), l'identifiant de
/// chaque périphérique accordé et son `writable`, sous-ensemble de la
/// demande.
pub fn résultats<'a>(
    accordés: impl IntoIterator<Item = &'a Périphérique>,
) -> HashMap<String, OwnedValue> {
    let devices: Vec<(String, HashMap<String, Value<'static>>)> = accordés
        .into_iter()
        .map(|p| {
            (
                p.id.clone(),
                HashMap::from([("writable".to_string(), Value::from(p.écriture))]),
            )
        })
        .collect();
    let mut r = HashMap::new();
    if let Ok(v) = OwnedValue::try_from(Value::from(devices)) {
        r.insert("devices".to_string(), v);
    }
    r
}

/// Largeur de la carte (logique).
pub const LARGEUR: u32 = 460;
/// Périphériques montrés en entier ; au-delà, la carte ne grandit plus.
const LIGNES_MAX: u32 = 5;

/// La taille de la carte : la tête, la note, le choix de retenir et les
/// boutons ; plus une ligne par périphérique (avec sa case quand ils sont
/// plusieurs).
pub fn taille(n: usize, retenable: bool) -> (u32, u32) {
    let n = (n as u32).clamp(1, LIGNES_MAX);
    let base = if retenable { 236 } else { 204 };
    (LARGEUR, base + 52 * n)
}

/// Résumé d'une demande pour le journal : nombre, accès demandés,
/// identifiants udev (jamais le numéro de série).
pub fn résumé(v: &[Périphérique]) -> String {
    let écriture = v.iter().filter(|p| p.écriture).count();
    let ids: Vec<String> = v
        .iter()
        .map(|p| p.ids().unwrap_or_else(|| "?".to_string()))
        .collect();
    format!(
        "{} périphérique(s) [{}], {} en écriture",
        v.len(),
        ids.join(", "),
        écriture
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ov(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    /// Une demande comme le frontend la forme, pour un concentrateur racine
    /// (les propriétés de udev de ce poste).
    fn demande(écriture: bool, props: &[(&str, &str)]) -> Demande {
        let props: HashMap<String, Value> = props
            .iter()
            .map(|(k, v)| (k.to_string(), Value::from(*v)))
            .collect();
        let info = HashMap::from([
            (
                "device-file".to_string(),
                ov(Value::from("/dev/bus/usb/001/001")),
            ),
            ("readable".to_string(), ov(Value::from(true))),
            ("properties".to_string(), ov(Value::from(props))),
        ]);
        let accès = HashMap::from([("writable".to_string(), ov(Value::from(écriture)))]);
        ("a1b2".to_string(), info, accès)
    }

    const RACINE: [(&str, &str); 7] = [
        ("ID_VENDOR_FROM_DATABASE", "Linux Foundation"),
        ("ID_MODEL_FROM_DATABASE", "2.0 root hub"),
        ("ID_VENDOR_ENC", "Linux\\x207.3.5-arch1-1\\x20xhci-hcd"),
        ("ID_MODEL_ENC", "xHCI\\x20Host\\x20Controller"),
        ("ID_VENDOR_ID", "1d6b"),
        ("ID_MODEL_ID", "0002"),
        ("ID_SERIAL", "Linux_7.3.5_xhci-hcd_0000:00:14.0"),
    ];

    #[test]
    fn demande_lue() {
        let v = lire(&[demande(false, &RACINE)]);
        assert_eq!(v.len(), 1);
        let p = &v[0];
        assert_eq!(p.id, "a1b2");
        assert_eq!(p.fabricant.as_deref(), Some("Linux Foundation"));
        assert_eq!(p.produit.as_deref(), Some("2.0 root hub"));
        assert_eq!(p.ids().as_deref(), Some("1d6b:0002"));
        assert_eq!(p.fichier.as_deref(), Some("/dev/bus/usb/001/001"));
        assert!(!p.écriture);
        assert_eq!(p.nom(), "Linux Foundation 2.0 root hub");
        assert_eq!(p.clé(), "usb:1d6b/0002/Linux_7.3.5_xhci-hcd_0000:00:14.0");
        assert!(p.retenable());
        // Écriture demandée.
        assert!(lire(&[demande(true, &RACINE)])[0].écriture);
    }

    #[test]
    fn noms_sans_base_de_données() {
        // Ce que le périphérique annonce, `\xHH` rendus.
        let p = &lire(&[demande(false, &RACINE[2..])])[0];
        assert_eq!(p.fabricant.as_deref(), Some("Linux 7.3.5-arch1-1 xhci-hcd"));
        assert_eq!(p.produit.as_deref(), Some("xHCI Host Controller"));
        // Le produit porte déjà le fabricant : pas deux fois.
        let p = &lire(&[demande(
            false,
            &[
                ("ID_VENDOR_FROM_DATABASE", "Logitech"),
                ("ID_MODEL_ENC", "Logitech\\x20USB\\x20Receiver"),
            ],
        )])[0];
        assert_eq!(p.nom(), "Logitech USB Receiver");
        // Rien que les identifiants.
        let p = &lire(&[demande(
            false,
            &[("ID_VENDOR_ID", "046D"), ("ID_MODEL_ID", "c52b")],
        )])[0];
        assert_eq!(p.nom(), "Périphérique USB 046d:c52b");
        assert_eq!(p.clé(), "usb:046d/c52b/");
        // Rien du tout : ni nom, ni clé retenable.
        let p = &lire(&[demande(false, &[])])[0];
        assert_eq!(p.nom(), "Périphérique USB inconnu");
        assert!(!p.retenable());
        // Le fabricant seul.
        let p = &lire(&[demande(false, &[("ID_VENDOR_FROM_DATABASE", "Arduino SA")])])[0];
        assert_eq!(p.nom(), "Périphérique USB de Arduino SA");
    }

    #[test]
    fn textes_nettoyés() {
        assert_eq!(décoder_enc("a\\x20b\\x2"), "a b\\x2");
        assert_eq!(décoder_enc("caf\\xc3\\xa9"), "café");
        // Un caractère de contrôle ne passe pas, la longueur est bornée.
        let p = &lire(&[demande(
            false,
            &[("ID_MODEL_ENC", "a\\x1b[31mb"), ("ID_VENDOR_ID", "zzzz")],
        )])[0];
        assert_eq!(p.produit.as_deref(), Some("a [31mb"));
        assert_eq!(p.vid, None);
        let long = "x".repeat(200);
        let p = &lire(&[demande(false, &[("ID_MODEL_FROM_DATABASE", long.as_str())])])[0];
        assert_eq!(p.produit.as_ref().unwrap().chars().count(), 80);
        // Un nœud hors de /dev n'est pas montré.
        let (id, mut info, accès) = demande(false, &RACINE);
        info.insert("device-file".into(), ov(Value::from("../etc/passwd")));
        assert_eq!(lire(&[(id, info, accès)])[0].fichier, None);
    }

    #[test]
    fn accords_retenus() {
        let mut p = lire(&[demande(false, &RACINE)]).remove(0);
        let v = valeurs_retenues(&p);
        assert_eq!(v[..2], ["yes".to_string(), "ro".to_string()]);
        assert_eq!(v[2], "Linux Foundation 2.0 root hub");
        assert!(couvre(&v, &p));
        // Lecture retenue : une demande d'écriture repose la question.
        p.écriture = true;
        assert!(!couvre(&v, &p));
        let rw = valeurs_retenues(&p);
        assert!(couvre(&rw, &p));
        // Un refus, ou rien : pas couvert.
        assert!(!couvre(&["no".to_string()], &p));
        assert!(!couvre(&[], &p));
        assert_eq!(
            libellé_retenu("usb:1d6b/0002/x", &v),
            "USB, Linux Foundation 2.0 root hub (lecture seule)"
        );
        assert_eq!(
            libellé_retenu("usb:1d6b/0002/x", &["yes".into(), "rw".into()]),
            "USB, 1d6b/0002/x (lecture et écriture)"
        );
    }

    #[test]
    fn résultats_formés() {
        let mut v = lire(&[demande(false, &RACINE), demande(true, &RACINE)]);
        v[1].id = "c3d4".into();
        let r = résultats(&v);
        let devices: Vec<(String, HashMap<String, OwnedValue>)> =
            r["devices"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].0, "a1b2");
        assert!(!bool::try_from(&devices[0].1["writable"]).unwrap());
        assert_eq!(devices[1].0, "c3d4");
        assert!(bool::try_from(&devices[1].1["writable"]).unwrap());
        // La signature de la spec.
        assert_eq!(r["devices"].value_signature().to_string(), "a(sa{sv})");
        // Rien d'accordé : une liste vide, toujours du bon type.
        let r = résultats(&[]);
        assert_eq!(r["devices"].value_signature().to_string(), "a(sa{sv})");
    }

    #[test]
    fn taille_et_résumé() {
        let (l, un) = taille(1, true);
        assert_eq!(l, LARGEUR);
        assert!(taille(3, true).1 > un);
        assert!(taille(1, false).1 < un);
        assert_eq!(taille(40, true), taille(LIGNES_MAX as usize, true));
        let v = lire(&[demande(true, &RACINE)]);
        let r = résumé(&v);
        assert_eq!(r, "1 périphérique(s) [1d6b:0002], 1 en écriture");
        assert!(!r.contains("xhci"), "{r}");
    }
}
