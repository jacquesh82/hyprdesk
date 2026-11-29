//! Portail Screenshot (FDO.30, MLG-427) : la logique de la capture d'écran
//! et de la pipette demandées par une application, que le socle
//! `hyprdesk-portal` sert avec les outils de capture de hyprdesk (hyprshot,
//! grim : [`crate::capture`]) et la pipette hyprpicker.
//!
//! Le frontend (`xdg-desktop-portal` ≥ 1.18) garde l'autorisation : pour une
//! capture non interactive, il lit le magasin de permissions (table
//! `screenshot`), pose la question par le portail Access (la carte de
//! permission de hyprdesk, MLG-388) quand rien n'est rangé, y range la
//! réponse, puis appelle le backend avec `permission_store_checked`. Une
//! capture interactive passe par la carte de hyprdesk (zone, fenêtre,
//! écran) : le choix de l'utilisateur vaut accord. Sans l'indice (frontend
//! plus ancien), le socle lit lui-même le magasin ; il n'y écrit jamais.
//!
//! Ce module ne parle pas au bus et ne lance rien : il lit les options,
//! décide de la suite, forme les commandes, lit leurs sorties et les
//! résultats (`uri`, `color`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use zbus::zvariant::{OwnedValue, Value};

/// Interface du portail servie par le socle.
pub const SCREENSHOT: &str = "org.freedesktop.impl.portal.Screenshot";
/// Version servie : 3 (`target`, `AvailableTargets`).
pub const VERSION: u32 = 3;

/// Réponse « capturé » (ou couleur prise).
pub const OK: u32 = 0;
/// Réponse « annulé » : Annuler, Échap, la zone abandonnée.
pub const ANNULÉ: u32 = 1;
/// Réponse « autre » : la demande abandonnée par l'application, refusée par
/// le magasin, ou un outil absent.
pub const AUTRE: u32 = 2;

/// Entrée du magasin de permissions que lit le frontend.
pub const TABLE: &str = "screenshot";
pub const ID: &str = "screenshot";

/// Identifiant du choix de la carte interactive.
pub const CHOIX_CIBLE: &str = "cible";

/// Ce que l'on capture (`target` de la version 3 de la spec).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cible {
    /// Tout l'écran : tous les écrans, d'un coup.
    Écran,
    /// Une fenêtre choisie par l'utilisateur.
    Fenêtre,
    /// Une zone choisie par l'utilisateur.
    Zone,
    /// La fenêtre active.
    FenêtreActive,
}

impl Cible {
    /// Dans l'ordre de la carte : la zone d'abord (le geste le plus courant).
    pub const TOUTES: [Cible; 4] = [
        Cible::Zone,
        Cible::Fenêtre,
        Cible::Écran,
        Cible::FenêtreActive,
    ];

    /// Le bit de la spec.
    pub fn bit(self) -> u32 {
        match self {
            Cible::Écran => 1,
            Cible::Fenêtre => 2,
            Cible::Zone => 4,
            Cible::FenêtreActive => 8,
        }
    }

    /// La cible d'une valeur de `target` (un seul bit, pas un masque).
    pub fn de_bit(v: u32) -> Option<Cible> {
        Cible::TOUTES.into_iter().find(|c| c.bit() == v)
    }

    /// Identifiant dans la carte (option du choix).
    pub fn id(self) -> &'static str {
        match self {
            Cible::Écran => "screen",
            Cible::Fenêtre => "window",
            Cible::Zone => "area",
            Cible::FenêtreActive => "active-window",
        }
    }

    pub fn de_id(id: &str) -> Option<Cible> {
        Cible::TOUTES.into_iter().find(|c| c.id() == id)
    }

    /// Libellé (clé de traduction).
    pub fn libellé(self) -> &'static str {
        match self {
            Cible::Écran => "Tout l'écran",
            Cible::Fenêtre => "Une fenêtre",
            Cible::Zone => "Une zone",
            Cible::FenêtreActive => "La fenêtre active",
        }
    }

    /// L'outil qu'elle demande : grim pour l'écran entier, hyprshot (qui
    /// choisit la fenêtre ou la zone avec slurp) pour le reste.
    pub fn outil(self) -> &'static str {
        match self {
            Cible::Écran => "grim",
            _ => "hyprshot",
        }
    }

    /// La commande qui écrit l'image PNG sur sa sortie, sans l'enregistrer
    /// ni la copier (`hyprshot -r`), sans notification.
    pub fn commande(self) -> (&'static str, Vec<&'static str>) {
        match self {
            Cible::Écran => ("grim", vec!["-t", "png", "-"]),
            Cible::Fenêtre => ("hyprshot", vec!["-z", "-s", "-r", "-m", "window"]),
            Cible::Zone => ("hyprshot", vec!["-z", "-s", "-r", "-m", "region"]),
            Cible::FenêtreActive => ("hyprshot", vec!["-s", "-r", "-m", "active", "-m", "window"]),
        }
    }
}

/// Les cibles possibles (`AvailableTargets`) d'après les outils présents.
pub fn disponibles(présent: impl Fn(&str) -> bool) -> u32 {
    Cible::TOUTES
        .into_iter()
        .filter(|c| présent(c.outil()) && (c.outil() != "hyprshot" || présent("grim")))
        .map(Cible::bit)
        .sum()
}

/// Les cibles d'un masque, dans l'ordre de la carte.
pub fn cibles_de(masque: u32) -> Vec<Cible> {
    Cible::TOUTES
        .into_iter()
        .filter(|c| masque & c.bit() != 0)
        .collect()
}

/// Une demande de capture, d'après ses options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Demande {
    /// `modal` (vrai par défaut).
    pub modal: bool,
    /// `interactive` (faux par défaut) : la carte de choix.
    pub interactive: bool,
    /// `target` ; une valeur inconnue est ignorée.
    pub cible: Option<Cible>,
    /// `permission_store_checked` : le frontend a trouvé l'accord rangé.
    pub permis: bool,
}

fn booléen(options: &HashMap<String, OwnedValue>, clé: &str, défaut: bool) -> bool {
    match options.get(clé).map(|v| &**v) {
        Some(Value::Bool(b)) => *b,
        _ => défaut,
    }
}

pub fn demande(options: &HashMap<String, OwnedValue>) -> Demande {
    let cible = match options.get("target").map(|v| &**v) {
        Some(Value::U32(v)) => Cible::de_bit(*v),
        _ => None,
    };
    Demande {
        modal: booléen(options, "modal", true),
        interactive: booléen(options, "interactive", false),
        cible,
        permis: booléen(options, "permission_store_checked", false),
    }
}

/// Ce que fait le socle d'une demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suite {
    /// La carte de choix (zone, fenêtre, écran), cette cible présélectionnée.
    Choisir(Cible),
    /// La question d'autorisation, puis la capture de cette cible.
    Demander(Cible),
    /// La capture, sans question.
    Capturer(Cible),
    /// Refusée par le magasin : rien n'est montré.
    Refuser,
}

/// La suite d'une demande : `magasin` est ce que le magasin de permissions
/// range pour l'application (`Some(true)` accordé, `Some(false)` refusé),
/// lu seulement quand le frontend ne l'a pas fait. La cible absente vaut
/// l'écran entier (le comportement d'avant la version 3), la zone pour la
/// carte.
pub fn suite(d: &Demande, magasin: Option<bool>) -> Suite {
    if d.interactive {
        return Suite::Choisir(d.cible.unwrap_or(Cible::Zone));
    }
    let c = d.cible.unwrap_or(Cible::Écran);
    match (d.permis, magasin) {
        (true, _) | (false, Some(true)) => Suite::Capturer(c),
        (false, Some(false)) => Suite::Refuser,
        (false, None) => Suite::Demander(c),
    }
}

/// La valeur rangée au magasin pour l'application (`yes` / `no`), `None`
/// sinon.
pub fn accord_rangé(valeurs: Option<&[String]>) -> Option<bool> {
    match valeurs?.first().map(|s| s.trim()) {
        Some("yes") => Some(true),
        Some("no") => Some(false),
        _ => None,
    }
}

/// La carte de choix : « Capture d'écran », ce que l'application demande,
/// la liste des cibles possibles, « Annuler » et « Capturer ». Elle reprend
/// la carte de permission (mêmes fenêtre, clavier et fermetures).
pub fn carte_choix(nom: &str, initiale: Cible, masque: u32) -> crate::portal_access::Demande {
    use crate::i18n::tr;
    let options: Vec<(String, String)> = cibles_de(masque)
        .into_iter()
        .map(|c| (c.id().to_string(), tr(c.libellé()).to_string()))
        .collect();
    crate::portal_access::Demande {
        titre: tr("Capture d'écran").to_string(),
        sous_titre: crate::tr!("{a} demande une capture d'écran", a = nom.to_string()).to_string(),
        corps: tr("L'image sera transmise à l'application.").to_string(),
        icône: Some("applets-screenshooter".into()),
        accorder: tr("Capturer").to_string(),
        refuser: tr("Annuler").to_string(),
        modal: true,
        choix: vec![crate::portal_access::Choix {
            id: CHOIX_CIBLE.into(),
            libellé: tr("Capturer").to_string(),
            options,
            initial: initiale.id().into(),
        }],
    }
}

/// La question d'autorisation (frontend sans `permission_store_checked`,
/// rien au magasin) : la réponse n'est pas rangée par le socle.
pub fn carte_permission(nom: &str) -> crate::portal_access::Demande {
    use crate::i18n::tr;
    crate::portal_access::Demande {
        titre: crate::tr!(
            "Permettre à {a} de faire une capture d'écran ?",
            a = nom.to_string()
        )
        .to_string(),
        sous_titre: tr("L'image sera transmise à l'application.").to_string(),
        corps: String::new(),
        icône: Some("applets-screenshooter".into()),
        accorder: tr("Autoriser").to_string(),
        refuser: tr("Refuser").to_string(),
        modal: true,
        choix: Vec::new(),
    }
}

/// La cible choisie sur la carte (valeur du choix), sinon l'initiale.
pub fn cible_choisie(valeurs: &[String], initiale: Cible) -> Cible {
    valeurs
        .first()
        .and_then(|v| Cible::de_id(v))
        .unwrap_or(initiale)
}

/// Une image PNG (signature).
pub fn est_png(octets: &[u8]) -> bool {
    octets.starts_with(b"\x89PNG\r\n\x1a\n")
}

/// Le fichier où ranger la capture : `nom` dans `dossier`, suffixé s'il
/// existe déjà (`…-2.png`).
pub fn fichier_libre(dossier: &Path, nom: &str) -> PathBuf {
    let p = dossier.join(nom);
    if !p.exists() {
        return p;
    }
    let (base, ext) = nom.rsplit_once('.').unwrap_or((nom, "png"));
    (2..)
        .map(|n| dossier.join(format!("{base}-{n}.{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(p)
}

/// Les résultats d'une capture : `uri` du fichier.
pub fn résultats_capture(fichier: &Path) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::new();
    if let Ok(v) = OwnedValue::try_from(Value::from(crate::quicklook::file_url(fichier))) {
        r.insert("uri".to_string(), v);
    }
    r
}

/// La pipette : hyprpicker, la couleur en hexadécimal sur sa sortie, sans
/// copie au presse-papiers ni notification.
pub const PIPETTE: &str = "hyprpicker";
pub const PIPETTE_ARGS: [&str; 4] = ["-f", "hex", "-b", "-q"];

/// La couleur lue sur la sortie de la pipette (`#RRGGBB`, dernière ligne
/// non vide), en composantes de 0 à 1.
pub fn couleur_de(sortie: &str) -> Option<(f64, f64, f64)> {
    let l = sortie.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    let h = l.strip_prefix('#').unwrap_or(l);
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let c = |i: usize| {
        u8::from_str_radix(&h[i..i + 2], 16)
            .ok()
            .map(|v| f64::from(v) / 255.0)
    };
    Some((c(0)?, c(2)?, c(4)?))
}

/// Les résultats d'une couleur prise : `color` (`(ddd)`).
pub fn résultats_couleur(c: (f64, f64, f64)) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::new();
    if let Ok(v) = OwnedValue::try_from(Value::from(c)) {
        r.insert("color".to_string(), v);
    }
    r
}

/// Ce qui part au journal du socle.
pub fn résumé(d: &Demande) -> String {
    format!(
        "interactive {}, cible {}, accord vérifié {}",
        d.interactive,
        d.cible.map(Cible::id).unwrap_or("-"),
        d.permis
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(v: &[(&str, Value<'static>)]) -> HashMap<String, OwnedValue> {
        v.iter()
            .map(|(k, v)| (k.to_string(), OwnedValue::try_from(v.clone()).unwrap()))
            .collect()
    }

    #[test]
    fn options_décodées() {
        let d = demande(&HashMap::new());
        assert_eq!(
            d,
            Demande {
                modal: true,
                interactive: false,
                cible: None,
                permis: false
            }
        );
        let d = demande(&opts(&[
            ("modal", Value::Bool(false)),
            ("interactive", Value::Bool(true)),
            ("target", Value::U32(2)),
            ("permission_store_checked", Value::Bool(true)),
        ]));
        assert!(!d.modal && d.interactive && d.permis);
        assert_eq!(d.cible, Some(Cible::Fenêtre));
        // Un masque, une valeur inconnue ou un mauvais type : pas de cible.
        for v in [Value::U32(3), Value::U32(16), Value::Str("1".into())] {
            assert_eq!(demande(&opts(&[("target", v)])).cible, None);
        }
    }

    #[test]
    fn cibles_et_bits() {
        for c in Cible::TOUTES {
            assert_eq!(Cible::de_bit(c.bit()), Some(c));
            assert_eq!(Cible::de_id(c.id()), Some(c));
        }
        assert_eq!(Cible::TOUTES.iter().map(|c| c.bit()).sum::<u32>(), 15);
        assert_eq!(disponibles(|p| ["grim", "hyprshot"].contains(&p)), 15);
        assert_eq!(disponibles(|p| p == "grim"), 1);
        // hyprshot sans grim ne capture rien.
        assert_eq!(disponibles(|p| p == "hyprshot"), 0);
        assert_eq!(disponibles(|_| false), 0);
        assert_eq!(cibles_de(5), vec![Cible::Zone, Cible::Écran]);
    }

    #[test]
    fn suite_de_la_demande() {
        let d = |interactive, cible, permis| Demande {
            modal: true,
            interactive,
            cible,
            permis,
        };
        // Interactive : la carte, quel que soit le magasin.
        assert_eq!(
            suite(&d(true, None, false), Some(false)),
            Suite::Choisir(Cible::Zone)
        );
        assert_eq!(
            suite(&d(true, Some(Cible::Écran), false), None),
            Suite::Choisir(Cible::Écran)
        );
        // Accord vérifié par le frontend : capture directe, l'écran entier
        // sans cible.
        assert_eq!(
            suite(&d(false, None, true), None),
            Suite::Capturer(Cible::Écran)
        );
        assert_eq!(
            suite(&d(false, Some(Cible::FenêtreActive), true), Some(false)),
            Suite::Capturer(Cible::FenêtreActive)
        );
        // Sans l'indice : le magasin décide, rien rangé → la question.
        assert_eq!(
            suite(&d(false, None, false), Some(true)),
            Suite::Capturer(Cible::Écran)
        );
        assert_eq!(suite(&d(false, None, false), Some(false)), Suite::Refuser);
        assert_eq!(
            suite(&d(false, Some(Cible::Zone), false), None),
            Suite::Demander(Cible::Zone)
        );
        let yes = vec!["yes".to_string()];
        let no = vec!["no".to_string()];
        assert_eq!(accord_rangé(Some(&yes)), Some(true));
        assert_eq!(accord_rangé(Some(&no)), Some(false));
        assert_eq!(accord_rangé(Some(&[])), None);
        assert_eq!(accord_rangé(None), None);
    }

    #[test]
    fn cartes() {
        let c = carte_choix("Essai", Cible::Fenêtre, 1 | 2 | 4);
        assert_eq!(c.choix.len(), 1);
        let ids: Vec<&str> = c.choix[0].options.iter().map(|(i, _)| i.as_str()).collect();
        assert_eq!(ids, ["area", "window", "screen"]);
        assert_eq!(c.choix[0].valeur_de_départ(), "window");
        assert!(c.sous_titre.contains("Essai"));
        // Une cible initiale indisponible : la première possible.
        let c = carte_choix("Essai", Cible::FenêtreActive, 1 | 4);
        assert_eq!(c.choix[0].valeur_de_départ(), "area");
        assert_eq!(cible_choisie(&["screen".into()], Cible::Zone), Cible::Écran);
        assert_eq!(cible_choisie(&["?".into()], Cible::Zone), Cible::Zone);
        assert_eq!(cible_choisie(&[], Cible::Fenêtre), Cible::Fenêtre);
        let p = carte_permission("Essai");
        assert!(p.titre.contains("Essai") && p.choix.is_empty());
    }

    #[test]
    fn commandes_sans_enregistrement_ni_copie() {
        for c in Cible::TOUTES {
            let (prog, args) = c.commande();
            assert_eq!(prog, c.outil());
            if prog == "hyprshot" {
                // Sur la sortie, sans fichier, sans presse-papiers ni bulle.
                assert!(args.contains(&"-r") && args.contains(&"-s"));
                assert!(!args.contains(&"--clipboard-only") && !args.contains(&"-o"));
            } else {
                assert_eq!(args.last(), Some(&"-"));
            }
        }
    }

    #[test]
    fn fichier_et_uri() {
        let d =
            std::env::temp_dir().join(format!("hyprdesk-portail-capture-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let a = fichier_libre(&d, "2026-11-29_04-10-00.png");
        assert_eq!(a, d.join("2026-11-29_04-10-00.png"));
        std::fs::write(&a, b"x").unwrap();
        assert_eq!(
            fichier_libre(&d, "2026-11-29_04-10-00.png"),
            d.join("2026-11-29_04-10-00-2.png")
        );
        let r = résultats_capture(Path::new("/home/u/Images/Captures/a b.png"));
        assert_eq!(
            String::try_from(r.get("uri").unwrap().try_clone().unwrap()).unwrap(),
            "file:///home/u/Images/Captures/a%20b.png"
        );
        assert!(est_png(b"\x89PNG\r\n\x1a\nreste"));
        assert!(!est_png(b"") && !est_png(b"GIF89a"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn couleur_de_la_pipette() {
        assert_eq!(couleur_de("#FF0000\n"), Some((1.0, 0.0, 0.0)));
        assert_eq!(couleur_de("\n00ff80\n\n"), Some((0.0, 1.0, 128.0 / 255.0)));
        assert_eq!(couleur_de(""), None);
        assert_eq!(couleur_de("#FFF"), None);
        assert_eq!(couleur_de("#GG0000"), None);
        let r = résultats_couleur((1.0, 0.5, 0.0));
        let v = <(f64, f64, f64)>::try_from(r.get("color").unwrap().try_clone().unwrap()).unwrap();
        assert_eq!(v, (1.0, 0.5, 0.0));
    }
}
