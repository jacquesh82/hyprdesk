//! Portail DynamicLauncher (FDO.33, MLG-430) : la logique de la carte qui
//! confirme l'ajout d'un lanceur d'application (un raccourci d'application
//! web d'un navigateur, le lanceur qu'installe une logithèque…).
//!
//! Le partage des rôles est celui de la spec (xdg-desktop-portal 1.22) :
//! l'implémentation, servie par le socle `hyprdesk-portal`, montre la carte
//! (`PrepareInstall` : l'icône, le nom à modifier, l'adresse d'une
//! application web) et dit si une application peut installer sans carte
//! (`RequestInstallToken`) ; le frontend tient les jetons, puis `Install` et
//! `Uninstall` y écrivent et retirent le `.desktop` (dans
//! `$XDG_DATA_HOME/xdg-desktop-portal/applications/`, lié depuis
//! `$XDG_DATA_HOME/applications/`) et l'icône (`…/xdg-desktop-portal/icons/`,
//! `Icon=` en chemin absolu). Le Lanceur et le dock relisent ces dossiers
//! dès qu'ils changent (`launch::apps_changes`) : le lanceur paraît aussitôt,
//! trouvé par son nom, et par `GenericName`, `Keywords` et la commande de
//! `Exec` que l'application a écrits (MLG-443).
//!
//! Ce module ne parle pas au bus : il lit les options et l'icône reçues
//! (`GBytesIcon` sérialisée), contrôle le nom choisi, forme les résultats, et
//! dit quelles applications ont droit au jeton.

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

/// Interface du portail servie par le socle.
pub const DYNAMIC_LAUNCHER: &str = "org.freedesktop.impl.portal.DynamicLauncher";
/// Version de l'interface (« describes version 1 », 1.22).
pub const VERSION: u32 = 1;

/// Types de lanceur (`SupportedLauncherTypes`, `launcher_type`).
pub const APPLICATION: u32 = 1;
pub const WEBAPP: u32 = 2;
/// Les types que la carte sait montrer : les deux.
pub const TYPES: u32 = APPLICATION | WEBAPP;

/// Réponse « ajouté » (le bouton « Ajouter »).
pub const AJOUTÉ: u32 = 0;
/// Réponse « annulé » : « Annuler », Échap, la fenêtre fermée.
pub const ANNULÉ: u32 = 1;
/// Réponse « autre » : la demande abandonnée (`Request.Close`, départ de
/// l'application) ou impossible à montrer.
pub const AUTRE: u32 = 2;

/// Le nom le plus long gardé (en caractères) : un nom de menu, pas un texte.
pub const NOM_MAX: usize = 120;

/// Applications qui ont droit à `RequestInstallToken` (installer sans carte) :
/// celles qui ont leur propre interface d'installation, comme le veut la spec
/// (« GNOME Software and KDE Discover »), et hyprdesk lui-même. Toute autre
/// application passe par la carte.
pub const JETON_PERMIS: &[&str] = &[
    "org.gnome.Software",
    "org.gnome.SoftwareDevel",
    "org.kde.discover",
    "hyprdesk",
];

/// Le type de lanceur demandé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Application,
    Webapp,
}

/// Les options de `PrepareInstall`, aux valeurs par défaut de la spec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// `modal` (vrai par défaut).
    pub modal: bool,
    pub type_: Type,
    /// `target` : l'adresse d'une application web, montrée sur la carte.
    pub cible: Option<String>,
    /// `editable_name` (vrai par défaut).
    pub nom_modifiable: bool,
    /// `editable_icon` (faux par défaut) : la carte ne change pas l'icône,
    /// ce que la spec permet (« if the implementation supports this »).
    pub icône_modifiable: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            modal: true,
            type_: Type::Application,
            cible: None,
            nom_modifiable: true,
            icône_modifiable: false,
        }
    }
}

fn booléen(options: &HashMap<String, OwnedValue>, clé: &str) -> Option<bool> {
    options.get(clé).and_then(|v| bool::try_from(v).ok())
}

/// Lit les options de `PrepareInstall` ; une clé absente ou d'un autre type
/// garde sa valeur par défaut. Un `launcher_type` inconnu est lu comme une
/// application ; `target` n'est gardé que pour une application web.
pub fn options(options: &HashMap<String, OwnedValue>) -> Options {
    let d = Options::default();
    let type_ = match options
        .get("launcher_type")
        .and_then(|v| u32::try_from(v).ok())
    {
        Some(WEBAPP) => Type::Webapp,
        _ => Type::Application,
    };
    let cible = options
        .get("target")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .filter(|_| type_ == Type::Webapp);
    Options {
        modal: booléen(options, "modal").unwrap_or(d.modal),
        type_,
        cible,
        nom_modifiable: booléen(options, "editable_name").unwrap_or(d.nom_modifiable),
        icône_modifiable: booléen(options, "editable_icon").unwrap_or(d.icône_modifiable),
    }
}

/// Le format d'une icône reçue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Svg,
}

/// L'icône reçue (`icon_v`), prête à montrer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icône {
    pub format: Format,
    pub octets: Vec<u8>,
    /// Largeur et hauteur d'une image PNG ou JPEG, si l'en-tête les dit.
    pub taille: Option<(u32, u32)>,
}

/// Le format d'après les premiers octets (signature PNG, marqueur JPEG,
/// texte SVG ou XML) ; `None` pour tout autre contenu.
pub fn format_de(octets: &[u8]) -> Option<Format> {
    if octets.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(Format::Png);
    }
    if octets.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(Format::Jpeg);
    }
    let début = String::from_utf8_lossy(&octets[..octets.len().min(1024)]).to_lowercase();
    let début = début.trim_start_matches('\u{feff}').trim_start();
    if début.starts_with("<svg") || (début.starts_with("<?xml") && début.contains("<svg")) {
        return Some(Format::Svg);
    }
    None
}

/// Largeur et hauteur d'un PNG (bloc IHDR).
pub fn taille_png(o: &[u8]) -> Option<(u32, u32)> {
    if o.len() < 24 || &o[12..16] != b"IHDR" {
        return None;
    }
    let l = u32::from_be_bytes(o[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(o[20..24].try_into().ok()?);
    Some((l, h))
}

/// Largeur et hauteur d'un JPEG (premier marqueur SOF).
pub fn taille_jpeg(o: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 4 <= o.len() {
        if o[i] != 0xFF {
            return None;
        }
        let m = o[i + 1];
        // Bourrage, et marqueurs sans longueur.
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == 0x01 || (0xD0..=0xD7).contains(&m) {
            i += 2;
            continue;
        }
        let long = u16::from_be_bytes([o[i + 2], o[i + 3]]) as usize;
        let sof = matches!(m, 0xC0..=0xCF) && !matches!(m, 0xC4 | 0xC8 | 0xCC);
        if sof {
            if i + 9 > o.len() {
                return None;
            }
            let h = u16::from_be_bytes([o[i + 5], o[i + 6]]) as u32;
            let l = u16::from_be_bytes([o[i + 7], o[i + 8]]) as u32;
            return Some((l, h));
        }
        i += 2 + long;
    }
    None
}

/// Les octets d'une `GBytesIcon` sérialisée par `g_icon_serialize()` :
/// `('bytes', <ay>)`, dans une variante ou non. `None` pour une autre forme
/// (icône du thème, fichier), que la spec n'admet pas.
pub fn octets_de_l_icône(v: &Value<'_>) -> Option<Vec<u8>> {
    match v {
        Value::Value(inner) => octets_de_l_icône(inner),
        Value::Structure(s) => match s.fields() {
            [Value::Str(genre), données] if genre.as_str() == "bytes" => {
                let données = match données {
                    Value::Value(d) => d.as_ref(),
                    d => d,
                };
                match données {
                    Value::Array(a) => a.iter().map(|x| u8::try_from(x).ok()).collect(),
                    _ => None,
                }
            }
            _ => None,
        },
        _ => None,
    }
}

/// L'icône reçue, si elle est montrable : octets lus, format reconnu.
pub fn icône(v: &Value<'_>) -> Option<Icône> {
    let octets = octets_de_l_icône(v)?;
    let format = format_de(&octets)?;
    let taille = match format {
        Format::Png => taille_png(&octets),
        Format::Jpeg => taille_jpeg(&octets),
        Format::Svg => None,
    };
    Some(Icône {
        format,
        octets,
        taille,
    })
}

/// Le nom à écrire dans le `.desktop` : espaces de bord retirés, sauts de
/// ligne et tabulations changés en espaces (une valeur d'entrée tient sur
/// une ligne), espaces répétés réduits, [`NOM_MAX`] caractères au plus.
/// `None` s'il ne reste rien : « Ajouter » est alors grisé.
pub fn nom_choisi(saisi: &str) -> Option<String> {
    let nom: String = saisi
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|m| !m.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if nom.is_empty() {
        return None;
    }
    Some(
        nom.chars()
            .take(NOM_MAX)
            .collect::<String>()
            .trim_end()
            .to_string(),
    )
}

/// Les résultats d'un ajout : `name` (le nom choisi, ou celui de
/// l'application si le nom n'était pas modifiable) et `icon` (celle reçue :
/// la carte ne la change pas). `icon` est de type `v` dans le dictionnaire,
/// une variante dans la variante : le frontend refuse sinon la réponse
/// (« Expected type 'v' for option 'icon', got '(sv)' », mesuré avec
/// xdg-desktop-portal 1.22).
pub fn résultats(nom: &str, icon_v: &OwnedValue) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::new();
    if let Ok(v) = OwnedValue::try_from(Value::from(nom)) {
        r.insert("name".to_string(), v);
    }
    let icône = match Value::try_from(icon_v) {
        Ok(v @ Value::Value(_)) => Some(v),
        Ok(v) => Some(Value::Value(Box::new(v))),
        Err(_) => None,
    };
    if let Some(v) = icône.and_then(|v| OwnedValue::try_from(v).ok()) {
        r.insert("icon".to_string(), v);
    }
    r
}

/// Le nom final d'une demande acceptée : le nom saisi s'il est permis et
/// valable, sinon celui proposé par l'application (nettoyé de même).
pub fn nom_final(proposé: &str, saisi: Option<&str>, modifiable: bool) -> Option<String> {
    if modifiable && let Some(s) = saisi {
        return nom_choisi(s);
    }
    nom_choisi(proposé)
}

/// L'application `app_id` peut-elle installer un lanceur sans carte
/// (`RequestInstallToken`) ? Seulement celles de [`JETON_PERMIS`], par leur
/// identifiant exact (`.desktop` ôté) ; jamais une application sans
/// identifiant.
pub fn jeton_permis(app_id: &str) -> bool {
    let id = app_id.trim().trim_end_matches(".desktop");
    !id.is_empty() && JETON_PERMIS.contains(&id)
}

/// L'hôte d'une adresse web (`https://www.exemple.org:8443/app?x` →
/// `www.exemple.org`), pour la ligne courte de la carte ; `None` sans hôte.
pub fn hôte(cible: &str) -> Option<String> {
    let (_, reste) = cible.split_once("://")?;
    let autorité = reste.split(['/', '?', '#']).next()?;
    let autorité = autorité.rsplit_once('@').map_or(autorité, |(_, h)| h);
    let h = if autorité.starts_with('[') {
        autorité.split_once(']').map(|(h, _)| format!("{h}]"))?
    } else {
        autorité.split(':').next()?.to_string()
    };
    (!h.is_empty()).then(|| h.to_lowercase())
}

/// Largeur de la carte (logique).
pub const LARGEUR: u32 = 480;

/// La taille de la carte : la tête (icône, champ du nom), le texte, les
/// boutons ; plus deux lignes pour l'adresse d'une application web.
pub fn taille(o: &Options) -> (u32, u32) {
    let h = if o.cible.is_some() { 290 } else { 240 };
    (LARGEUR, h)
}

/// Résumé d'une demande pour le journal (jamais l'icône).
pub fn résumé(nom: &str, o: &Options, icône: Option<&Icône>) -> String {
    let icône = match icône {
        None => "icône illisible".to_string(),
        Some(i) => match (i.format, i.taille) {
            (f, Some((l, h))) => format!("{f:?} {l}×{h}"),
            (f, None) => format!("{f:?}"),
        },
    };
    format!(
        "« {nom} », {:?}{}, nom {}, {icône}",
        o.type_,
        o.cible
            .as_deref()
            .map(|c| format!(" ({c})"))
            .unwrap_or_default(),
        if o.nom_modifiable {
            "modifiable"
        } else {
            "fixe"
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ov(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    /// Un PNG minimal (signature et IHDR) de `l` × `h`.
    fn png(l: u32, h: u32) -> Vec<u8> {
        let mut o = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        o.extend(l.to_be_bytes());
        o.extend(h.to_be_bytes());
        o.extend([8, 6, 0, 0, 0]);
        o
    }

    /// `('bytes', <ay>)`, comme `g_icon_serialize()` d'une `GBytesIcon`.
    fn icon_v(octets: &[u8]) -> OwnedValue {
        ov(Value::from(zbus::zvariant::Structure::from((
            "bytes",
            Value::from(octets.to_vec()),
        ))))
    }

    #[test]
    fn options_par_défaut_et_lues() {
        assert_eq!(options(&HashMap::new()), Options::default());
        let d = Options::default();
        assert!(d.modal && d.nom_modifiable && !d.icône_modifiable);
        let mut o = HashMap::new();
        o.insert("launcher_type".to_string(), ov(Value::from(WEBAPP)));
        o.insert(
            "target".to_string(),
            ov(Value::from(" https://exemple.org/app ")),
        );
        o.insert("editable_name".to_string(), ov(Value::from(false)));
        o.insert("modal".to_string(), ov(Value::from(false)));
        // D'un autre type : ignorée.
        o.insert("editable_icon".to_string(), ov(Value::from("oui")));
        let l = options(&o);
        assert_eq!(l.type_, Type::Webapp);
        assert_eq!(l.cible.as_deref(), Some("https://exemple.org/app"));
        assert!(!l.nom_modifiable && !l.modal && !l.icône_modifiable);
        // `target` d'une application : pas montré ; type inconnu : application.
        o.insert("launcher_type".to_string(), ov(Value::from(7u32)));
        let l = options(&o);
        assert_eq!(l.type_, Type::Application);
        assert_eq!(l.cible, None);
    }

    #[test]
    fn formats_et_tailles() {
        assert_eq!(format_de(&png(64, 48)), Some(Format::Png));
        assert_eq!(taille_png(&png(64, 48)), Some((64, 48)));
        assert_eq!(taille_png(b"\x89PNG"), None);
        let svg = br#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"/>"#;
        assert_eq!(format_de(svg), Some(Format::Svg));
        assert_eq!(format_de(b"  <svg width='1'/>"), Some(Format::Svg));
        assert_eq!(format_de(b"<?xml version='1.0'?><html/>"), None);
        assert_eq!(format_de(b"GIF89a"), None);
        // JPEG : SOI, APP0 (longueur 16), SOF0 de 300 × 200.
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        j.extend([0u8; 14]);
        j.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0xC8, 0x01, 0x2C, 0x03]);
        assert_eq!(format_de(&j), Some(Format::Jpeg));
        assert_eq!(taille_jpeg(&j), Some((300, 200)));
        // DHT (C4) n'est pas un SOF ; coupé avant : rien.
        let mut k = vec![0xFF, 0xD8, 0xFF, 0xC4, 0x00, 0x04, 0x00, 0x00];
        k.extend([0xFF, 0xC2, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x20]);
        assert_eq!(taille_jpeg(&k), Some((32, 16)));
        assert_eq!(taille_jpeg(&[0xFF, 0xD8, 0xFF, 0xC0, 0x00]), None);
    }

    #[test]
    fn icône_sérialisée_lue() {
        let v = icon_v(&png(128, 128));
        let i = icône(&v).unwrap();
        assert_eq!(i.format, Format::Png);
        assert_eq!(i.taille, Some((128, 128)));
        // Dans une variante de plus : lue aussi.
        let enrobée = Value::Value(Box::new(Value::from(v.try_clone().unwrap())));
        assert_eq!(octets_de_l_icône(&enrobée), Some(png(128, 128)));
        // Une icône du thème (`('themed', <['x']>)`) : pas de GBytesIcon.
        let thème = ov(Value::from(zbus::zvariant::Structure::from((
            "themed",
            Value::from(vec!["web-browser".to_string()]),
        ))));
        assert_eq!(icône(&thème), None);
        // Des octets d'un format inconnu : pas montrable.
        assert_eq!(icône(&icon_v(b"GIF89a....")), None);
        assert_eq!(icône(&Value::from("bytes")), None);
    }

    #[test]
    fn nom_contrôlé() {
        assert_eq!(
            nom_choisi("  Mon  appli \n web\t"),
            Some("Mon appli web".into())
        );
        assert_eq!(nom_choisi(" \n\t "), None);
        assert_eq!(nom_choisi(""), None);
        let long = "é".repeat(NOM_MAX + 30);
        assert_eq!(nom_choisi(&long).unwrap().chars().count(), NOM_MAX);
        // Le nom saisi seulement s'il est modifiable.
        assert_eq!(
            nom_final("Exemple", Some("Autre"), true).as_deref(),
            Some("Autre")
        );
        assert_eq!(
            nom_final("Exemple", Some("Autre"), false).as_deref(),
            Some("Exemple")
        );
        assert_eq!(nom_final("Exemple", Some("  "), true), None);
        assert_eq!(
            nom_final(" Exemple ", None, true).as_deref(),
            Some("Exemple")
        );
    }

    #[test]
    fn résultats_formés() {
        let v = icon_v(&png(16, 16));
        let r = résultats("Exemple", &v);
        assert_eq!(<&str>::try_from(&r["name"]).unwrap(), "Exemple");
        assert_eq!(octets_de_l_icône(&r["icon"]), Some(png(16, 16)));
        assert_eq!(r.len(), 2);
        // `icon` : une variante (`v`) dans le dictionnaire, jamais `(sv)` nu ;
        // une icône déjà enrobée ne l'est pas deux fois.
        assert!(matches!(&*r["icon"], Value::Value(_)));
        assert_eq!(r["icon"].value_signature().to_string(), "v");
        let enrobée =
            OwnedValue::try_from(Value::Value(Box::new(Value::try_from(&v).unwrap()))).unwrap();
        let r2 = résultats("Exemple", &enrobée);
        match &*r2["icon"] {
            Value::Value(i) => assert!(matches!(**i, Value::Structure(_))),
            autre => panic!("{autre:?}"),
        }
    }

    #[test]
    fn jeton_réservé_aux_logithèques() {
        assert!(jeton_permis("org.gnome.Software"));
        assert!(jeton_permis("org.kde.discover.desktop"));
        assert!(jeton_permis("hyprdesk"));
        assert!(!jeton_permis(""));
        assert!(!jeton_permis("  "));
        assert!(!jeton_permis("org.mozilla.firefox"));
        // Pas de préfixe : un identifiant voisin n'y a pas droit.
        assert!(!jeton_permis("org.gnome.Software.Faux"));
    }

    #[test]
    fn hôte_de_l_adresse() {
        assert_eq!(
            hôte("https://WWW.Exemple.org:8443/app?x=1#y").as_deref(),
            Some("www.exemple.org")
        );
        assert_eq!(
            hôte("http://moi@exemple.org").as_deref(),
            Some("exemple.org")
        );
        assert_eq!(hôte("https://[::1]:8080/").as_deref(), Some("[::1]"));
        assert_eq!(hôte("exemple.org"), None);
        assert_eq!(hôte("file:///tmp/x"), None);
    }

    #[test]
    fn taille_et_résumé() {
        let mut o = Options::default();
        assert_eq!(taille(&o), (LARGEUR, 240));
        o.cible = Some("https://exemple.org".into());
        o.type_ = Type::Webapp;
        assert!(taille(&o).1 > 240);
        let i = icône(&icon_v(&png(64, 64)));
        let r = résumé("Exemple", &o, i.as_ref());
        assert!(r.contains("Webapp (https://exemple.org)"), "{r}");
        assert!(r.contains("Png 64×64"), "{r}");
        assert!(résumé("X", &Options::default(), None).contains("icône illisible"));
    }
}
