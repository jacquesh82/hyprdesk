//! Portail Account (FDO.29, MLG-426) : la logique de la carte qui demande
//! avant de donner à une application le nom et l'avatar de l'utilisateur.
//!
//! `GetUserInformation` (xdg-desktop-portal 1.22) : l'implémentation, servie
//! par le socle `hyprdesk-portal` ([`crate::portal_compte_bus`]), montre la
//! carte ([`crate::portal_compte_carte`]) avec le nom, l'avatar et la raison
//! donnée par l'application (`reason`) ; « Partager » rend `id`
//! (l'identifiant de connexion), `name` (le nom complet) et `image`
//! (l'adresse `file://` de l'avatar, s'il y en a un) ; « Refuser » rend 1.
//! Le frontend passe l'avatar à une application isolée par le portail de
//! documents. Le compte est lu par le service du cœur [`crate::compte`]
//! (AccountsService s'il tourne, passwd, `~/.face`).
//!
//! Ce module ne parle pas au bus : il lit la raison, forme les résultats et
//! dit la taille de la carte.

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

use crate::compte::{Compte, Source};

/// Interface du portail servie par le socle.
pub const ACCOUNT: &str = "org.freedesktop.impl.portal.Account";
/// Version de l'interface : 1 (le fichier d'interface de 1.22 n'en déclare
/// pas d'autre).
pub const VERSION: u32 = 1;

/// Réponse « partagé ».
pub const PARTAGÉ: u32 = 0;
/// Réponse « refusé » : « Refuser », Échap, la fenêtre fermée.
pub const REFUSÉ: u32 = 1;
/// Réponse « autre » : la demande abandonnée (`Request.Close`, départ de
/// l'application), le compte illisible, ou la carte impossible à montrer.
pub const AUTRE: u32 = 2;

/// La raison la plus longue montrée (en caractères) : une phrase ou deux.
pub const RAISON_MAX: usize = 400;

/// La raison donnée par l'application (`reason`), nettoyée : une ligne
/// (sauts de ligne, tabulations et caractères de contrôle changés en
/// espaces, espaces répétés réduits), [`RAISON_MAX`] caractères au plus
/// (coupée par « … ») ; `None` si absente, vide ou d'un autre type.
pub fn raison(options: &HashMap<String, OwnedValue>) -> Option<String> {
    let brute = options
        .get("reason")
        .and_then(|v| <&str>::try_from(v).ok())?;
    let r: String = brute
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|m| !m.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if r.is_empty() {
        return None;
    }
    if r.chars().count() <= RAISON_MAX {
        return Some(r);
    }
    let coupée: String = r.chars().take(RAISON_MAX - 1).collect();
    Some(format!("{}…", coupée.trim_end()))
}

/// Les résultats d'un partage : `id`, `name`, et `image` (adresse
/// `file://`) seulement s'il y a un avatar.
pub fn résultats(c: &Compte) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::new();
    let mut mettre = |k: &str, v: &str| {
        if let Ok(v) = OwnedValue::try_from(Value::from(v)) {
            r.insert(k.to_string(), v);
        }
    };
    mettre("id", &c.identifiant);
    mettre("name", &c.nom);
    if let Some(a) = &c.avatar {
        mettre("image", &crate::filechooser::file_uri(a));
    }
    r
}

/// Largeur de la carte (logique).
pub const LARGEUR: u32 = 460;
/// Caractères par ligne de la raison, à la largeur de la carte (estimé).
const PAR_LIGNE: usize = 56;
/// Lignes de raison prévues au plus : la raison la plus longue
/// ([`RAISON_MAX`]) y tient.
const LIGNES_MAX: usize = 8;

/// La taille de la carte : la tête, l'identité, la note et les boutons ;
/// plus la raison, à la hauteur de ses lignes.
pub fn taille(raison: Option<&str>) -> (u32, u32) {
    let lignes = match raison {
        Some(r) => r.chars().count().div_ceil(PAR_LIGNE).clamp(1, LIGNES_MAX),
        None => 1,
    };
    (LARGEUR, 250 + 18 * lignes as u32)
}

/// Résumé d'une demande pour le journal : jamais le nom ni l'avatar, seule
/// leur provenance.
pub fn résumé(raison: Option<&str>, c: &Compte) -> String {
    let source = |s: Source| match s {
        Source::AccountsService => "AccountsService",
        Source::Passwd => "passwd",
        Source::Face => "~/.face",
        Source::Identifiant => "identifiant",
    };
    format!(
        "raison {}, nom : {}, avatar : {}",
        raison.map_or("absente".to_string(), |r| format!(
            "donnée ({} car.)",
            r.chars().count()
        )),
        source(c.source_nom),
        c.source_avatar.map_or("aucun", source),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ov(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    fn compte(avatar: Option<&str>) -> Compte {
        Compte {
            uid: 1000,
            identifiant: "user".into(),
            nom: "Camille Martin".into(),
            source_nom: Source::Passwd,
            avatar: avatar.map(PathBuf::from),
            source_avatar: avatar.map(|_| Source::Face),
        }
    }

    #[test]
    fn raison_lue_et_nettoyée() {
        assert_eq!(raison(&HashMap::new()), None);
        let mut o = HashMap::new();
        o.insert(
            "reason".to_string(),
            ov(Value::from("  Pour signer\nvos recettes\t partagées. ")),
        );
        assert_eq!(
            raison(&o).as_deref(),
            Some("Pour signer vos recettes partagées.")
        );
        o.insert("reason".to_string(), ov(Value::from(" \n ")));
        assert_eq!(raison(&o), None);
        // D'un autre type : ignorée.
        o.insert("reason".to_string(), ov(Value::from(3u32)));
        assert_eq!(raison(&o), None);
        // Trop longue : coupée, « … » au bout.
        o.insert(
            "reason".to_string(),
            ov(Value::from("é".repeat(RAISON_MAX + 50))),
        );
        let r = raison(&o).unwrap();
        assert_eq!(r.chars().count(), RAISON_MAX);
        assert!(r.ends_with('…'));
        // Un caractère de contrôle ne passe pas.
        o.insert("reason".to_string(), ov(Value::from("a\u{1b}[31mb")));
        assert_eq!(raison(&o).as_deref(), Some("a [31mb"));
    }

    #[test]
    fn résultats_formés() {
        let r = résultats(&compte(Some("/home/user/mon avatar.png")));
        assert_eq!(<&str>::try_from(&r["id"]).unwrap(), "user");
        assert_eq!(<&str>::try_from(&r["name"]).unwrap(), "Camille Martin");
        assert_eq!(
            <&str>::try_from(&r["image"]).unwrap(),
            "file:///home/user/mon%20avatar.png"
        );
        assert_eq!(r.len(), 3);
        // Sans avatar : pas d'`image`.
        let r = résultats(&compte(None));
        assert_eq!(r.len(), 2);
        assert!(!r.contains_key("image"));
    }

    #[test]
    fn taille_selon_la_raison() {
        let (l, sans) = taille(None);
        assert_eq!(l, LARGEUR);
        assert_eq!(taille(Some("Courte.")).1, sans);
        let longue = "x".repeat(RAISON_MAX);
        assert!(taille(Some(&longue)).1 > sans);
        // Bornée : la raison la plus longue tient.
        assert_eq!(
            taille(Some(&"x".repeat(10 * RAISON_MAX))).1,
            250 + 18 * LIGNES_MAX as u32
        );
    }

    #[test]
    fn résumé_sans_donnée_personnelle() {
        let c = compte(Some("/home/user/.face"));
        let r = résumé(Some("Pour signer."), &c);
        assert!(!r.contains("Camille") && !r.contains("user"), "{r}");
        assert!(
            r.contains("donnée (12 car.)") && r.contains("~/.face"),
            "{r}"
        );
        assert!(résumé(None, &compte(None)).contains("avatar : aucun"));
    }
}
