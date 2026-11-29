//! Portail Access (FDO.8, MLG-388) : la logique du dialogue de permission
//! que le socle `hyprdesk-portal` montre au thème de hyprdesk, à la place de
//! celui de GTK. Le frontend (`xdg-desktop-portal`) appelle
//! `org.freedesktop.impl.portal.Access.AccessDialog` quand une application
//! demande la caméra, la position, une capture d'écran, un fond d'écran ou
//! l'arrière-plan sans réponse au magasin de permissions ; il y range
//! lui-même la réponse rendue ici (tables `devices`, `location`…), le backend
//! n'y touche pas.
//!
//! Ce module ne parle pas au bus : il lit les options de la demande (titre,
//! sous-titre, corps, icône, libellés, choix de la spec), choisit l'icône et
//! le nom de l'application, et forme les résultats (`choices`, `a(ss)`).

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

/// Interface du portail servie par le socle.
pub const ACCESS: &str = "org.freedesktop.impl.portal.Access";

/// Réponse « accordé » de la spec (le bouton d'accord).
pub const ACCORDÉ: u32 = 0;
/// Réponse « refusé » : le bouton de refus, Échap, la fenêtre fermée.
pub const REFUSÉ: u32 = 1;
/// Réponse « autre » : la demande abandonnée (`Request.Close`, départ de
/// l'application) ou impossible à montrer.
pub const AUTRE: u32 = 2;

/// Un choix de la spec (`choices`, `a(ssa(ss)s)`) : identifiant, libellé,
/// options (`id`, libellé) et valeur initiale. Sans options, c'est une case
/// à cocher, qui vaut `"true"` ou `"false"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choix {
    pub id: String,
    pub libellé: String,
    pub options: Vec<(String, String)>,
    pub initial: String,
}

impl Choix {
    /// Une case à cocher (aucune option à choisir).
    pub fn est_une_case(&self) -> bool {
        self.options.is_empty()
    }

    /// La valeur de départ : la case cochée si `initial` vaut `"true"` ; pour
    /// une liste, l'option initiale si elle existe, sinon la première.
    pub fn valeur_de_départ(&self) -> String {
        if self.est_une_case() {
            if self.initial == "true" {
                "true".into()
            } else {
                "false".into()
            }
        } else if self.options.iter().any(|(id, _)| *id == self.initial) {
            self.initial.clone()
        } else {
            self.options
                .first()
                .map(|(id, _)| id.clone())
                .unwrap_or_default()
        }
    }

    /// Une valeur admise pour ce choix (case : `"true"` / `"false"` ; liste :
    /// l'identifiant d'une de ses options).
    pub fn admet(&self, valeur: &str) -> bool {
        if self.est_une_case() {
            valeur == "true" || valeur == "false"
        } else {
            self.options.iter().any(|(id, _)| id == valeur)
        }
    }
}

/// Une demande d'accès, telle que la carte la montre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demande {
    pub titre: String,
    pub sous_titre: String,
    pub corps: String,
    /// Icône nommée par la demande (`icon`, souvent symbolique :
    /// `camera-web-symbolic`, `find-location-symbolic`).
    pub icône: Option<String>,
    pub accorder: String,
    pub refuser: String,
    /// `modal` de la spec (vrai par défaut) : le dialogue est modal pour la
    /// fenêtre de l'application (xdg-dialog, MLG-434).
    pub modal: bool,
    pub choix: Vec<Choix>,
}

fn chaîne(options: &HashMap<String, OwnedValue>, clé: &str) -> Option<String> {
    match &**options.get(clé)? {
        Value::Str(s) if !s.as_str().trim().is_empty() => Some(s.as_str().to_string()),
        _ => None,
    }
}

/// Les choix de la spec décodés ; une forme autre que `a(ssa(ss)s)` donne
/// une liste vide (la demande reste montrable sans ses choix).
pub fn choix(options: &HashMap<String, OwnedValue>) -> Vec<Choix> {
    let Some(v) = options.get("choices") else {
        return Vec::new();
    };
    let Ok(v) = v.try_clone() else {
        return Vec::new();
    };
    let Ok(brut) = Vec::<(String, String, Vec<(String, String)>, String)>::try_from(v) else {
        return Vec::new();
    };
    brut.into_iter()
        .filter(|(id, ..)| !id.is_empty())
        .map(|(id, libellé, options, initial)| Choix {
            id,
            libellé,
            options,
            initial,
        })
        .collect()
}

/// La demande d'après les arguments de `AccessDialog` : les libellés de
/// l'application, sinon « Autoriser » et « Refuser ».
pub fn demande(
    titre: &str,
    sous_titre: &str,
    corps: &str,
    options: &HashMap<String, OwnedValue>,
) -> Demande {
    let modal = match options.get("modal").map(|v| &**v) {
        Some(Value::Bool(b)) => *b,
        _ => true,
    };
    Demande {
        titre: titre.trim().to_string(),
        sous_titre: sous_titre.trim().to_string(),
        corps: corps.trim().to_string(),
        icône: chaîne(options, "icon"),
        accorder: chaîne(options, "grant_label")
            .unwrap_or_else(|| crate::i18n::tr("Autoriser").to_string()),
        refuser: chaîne(options, "deny_label")
            .unwrap_or_else(|| crate::i18n::tr("Refuser").to_string()),
        modal,
        choix: choix(options),
    }
}

/// Les valeurs de départ des choix, dans leur ordre.
pub fn valeurs_de_départ(choix: &[Choix]) -> Vec<String> {
    choix.iter().map(Choix::valeur_de_départ).collect()
}

/// Les résultats `choices` (`a(ss)`) rendus à l'accord : un couple
/// (identifiant, valeur) par choix ; une valeur absente ou non admise est
/// remplacée par la valeur de départ.
pub fn résultats(choix: &[Choix], valeurs: &[String]) -> Vec<(String, String)> {
    choix
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let v = valeurs
                .get(i)
                .filter(|v| c.admet(v))
                .cloned()
                .unwrap_or_else(|| c.valeur_de_départ());
            (c.id.clone(), v)
        })
        .collect()
}

/// L'application de `app_id` parmi les installées (`.desktop` retiré).
pub fn application<'a>(
    app_id: &str,
    apps: &'a [crate::launch::AppInfo],
) -> Option<&'a crate::launch::AppInfo> {
    let id = app_id.trim().trim_end_matches(".desktop");
    if id.is_empty() {
        return None;
    }
    apps.iter().find(|a| a.id == id)
}

/// Le nom montré : celui de l'application installée, sinon son
/// identifiant, sinon « Une application » (application hôte sans
/// identifiant).
pub fn nom_de_l_application(app_id: &str, apps: &[crate::launch::AppInfo]) -> String {
    if let Some(a) = application(app_id, apps)
        && !a.name.trim().is_empty()
    {
        return a.name.clone();
    }
    let id = app_id.trim().trim_end_matches(".desktop");
    if id.is_empty() {
        crate::i18n::tr("Une application").to_string()
    } else {
        id.to_string()
    }
}

/// Les icônes à chercher, dans l'ordre : celle de l'application (on voit
/// qui demande), puis celle de la demande (ce qui est demandé), puis une
/// icône générique.
pub fn icônes(demande: &Demande, app_id: &str, apps: &[crate::launch::AppInfo]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if let Some(i) = application(app_id, apps).and_then(|a| a.icon.clone()) {
        v.push(i);
    }
    if let Some(i) = &demande.icône {
        v.push(i.clone());
    }
    v.push("dialog-password".into());
    v.push("application-x-executable".into());
    v.dedup();
    v
}

/// Largeur de la carte de permission (logique).
pub const LARGEUR: u32 = 520;

/// La taille de la carte d'après la demande : la tête (icône, titre,
/// sous-titre) et les boutons, plus le corps (une ligne par tranche de
/// 70 caractères), une ligne par case, l'intitulé et les options d'une
/// liste ; bornée à 640 px.
pub fn taille(d: &Demande) -> (u32, u32) {
    let mut h: u32 = 150;
    if !d.corps.is_empty() {
        let lignes: u32 = d
            .corps
            .lines()
            .map(|l| (l.chars().count() as u32).div_ceil(70).max(1))
            .sum();
        h += 12 + 17 * lignes;
    }
    for c in &d.choix {
        h += if c.est_une_case() {
            30
        } else {
            30 + 26 * c.options.len() as u32
        };
    }
    (LARGEUR, h.min(640))
}

/// Ce qui part au journal du socle (jamais le corps entier : il peut nommer
/// un fichier ou un appareil) — titre, icône, choix.
pub fn résumé(d: &Demande) -> String {
    let choix: Vec<&str> = d.choix.iter().map(|c| c.id.as_str()).collect();
    format!(
        "« {} », icône {}, choix [{}]",
        d.titre,
        d.icône.as_deref().unwrap_or("-"),
        choix.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ov<'a>(v: impl Into<Value<'a>>) -> OwnedValue {
        OwnedValue::try_from(v.into()).unwrap()
    }

    /// La caméra telle que xdg-desktop-portal 1.22 la demande (camera.c) :
    /// icône, libellés, aucun choix.
    fn caméra() -> HashMap<String, OwnedValue> {
        let mut o = HashMap::new();
        o.insert("icon".into(), ov("camera-web-symbolic"));
        o.insert("grant_label".into(), ov("Allow"));
        o.insert("deny_label".into(), ov("Don't allow"));
        o
    }

    fn app(id: &str, name: &str, icon: Option<&str>) -> crate::launch::AppInfo {
        crate::launch::AppInfo {
            generic_name: None,
            keywords: Vec::new(),
            program: None,
            id: id.into(),
            name: name.into(),
            icon: icon.map(String::from),
            wm_class: None,
            mime_types: Vec::new(),
            categories: Vec::new(),
            available: true,
        }
    }

    #[test]
    fn demande_de_la_caméra() {
        let d = demande(
            " Allow Cheese to Use the Camera? ",
            "Cheese wants to access the camera",
            "",
            &caméra(),
        );
        assert_eq!(d.titre, "Allow Cheese to Use the Camera?");
        assert_eq!(d.sous_titre, "Cheese wants to access the camera");
        assert_eq!(d.corps, "");
        assert_eq!(d.icône.as_deref(), Some("camera-web-symbolic"));
        assert_eq!(d.accorder, "Allow");
        assert_eq!(d.refuser, "Don't allow");
        assert!(d.modal);
        assert!(d.choix.is_empty());
    }

    /// Sans libellés ni icône : ceux de hyprdesk ; `modal` lu ; une valeur
    /// vide ou d'un autre type est ignorée.
    #[test]
    fn libellés_par_défaut_et_modal() {
        let mut o = HashMap::new();
        o.insert("modal".into(), ov(false));
        o.insert("grant_label".into(), ov("  "));
        o.insert("deny_label".into(), ov(3u32));
        o.insert("icon".into(), ov(true));
        let d = demande("T", "", "", &o);
        assert!(!d.modal);
        assert_eq!(d.accorder, crate::i18n::tr("Autoriser"));
        assert_eq!(d.refuser, crate::i18n::tr("Refuser"));
        assert_eq!(d.icône, None);
        assert!(demande("T", "", "", &HashMap::new()).modal);
    }

    /// Les choix de la spec : une case et une liste ; une forme fausse donne
    /// une liste vide.
    #[test]
    fn choix_décodés() {
        let mut o = HashMap::new();
        o.insert(
            "choices".into(),
            ov(vec![
                (
                    "remember".to_string(),
                    "Se souvenir".to_string(),
                    Vec::<(String, String)>::new(),
                    "true".to_string(),
                ),
                (
                    "accuracy".to_string(),
                    "Précision".to_string(),
                    vec![
                        ("city".to_string(), "Ville".to_string()),
                        ("exact".to_string(), "Exacte".to_string()),
                    ],
                    "exact".to_string(),
                ),
                (
                    String::new(),
                    "sans identifiant".to_string(),
                    Vec::new(),
                    String::new(),
                ),
            ]),
        );
        let c = choix(&o);
        assert_eq!(c.len(), 2);
        assert!(c[0].est_une_case());
        assert_eq!(c[0].valeur_de_départ(), "true");
        assert!(!c[1].est_une_case());
        assert_eq!(c[1].valeur_de_départ(), "exact");
        let mut faux = HashMap::new();
        faux.insert("choices".into(), ov("pas une liste"));
        assert!(choix(&faux).is_empty());
        assert!(choix(&HashMap::new()).is_empty());
    }

    /// Valeur de départ : case non cochée hors `"true"` ; liste sur la
    /// première option si l'initiale n'existe pas.
    #[test]
    fn valeurs_de_départ_et_admises() {
        let case = Choix {
            id: "c".into(),
            libellé: "C".into(),
            options: Vec::new(),
            initial: "oui".into(),
        };
        let liste = Choix {
            id: "l".into(),
            libellé: "L".into(),
            options: vec![("a".into(), "A".into()), ("b".into(), "B".into())],
            initial: "z".into(),
        };
        assert_eq!(
            valeurs_de_départ(&[case.clone(), liste.clone()]),
            vec!["false", "a"]
        );
        assert!(case.admet("true") && case.admet("false") && !case.admet("a"));
        assert!(liste.admet("b") && !liste.admet("true"));
        // Résultats : valeur gardée si admise, sinon la valeur de départ ;
        // une valeur manquante aussi.
        assert_eq!(
            résultats(
                &[case.clone(), liste.clone()],
                &["true".into(), "zz".into()]
            ),
            vec![
                ("c".to_string(), "true".to_string()),
                ("l".to_string(), "a".to_string())
            ]
        );
        assert_eq!(
            résultats(&[case, liste], &[]),
            vec![
                ("c".to_string(), "false".to_string()),
                ("l".to_string(), "a".to_string())
            ]
        );
    }

    /// Le nom et les icônes de l'application qui demande.
    #[test]
    fn application_qui_demande() {
        let apps = vec![
            app("org.gnome.Cheese", "Cheese", Some("org.gnome.Cheese")),
            app("sans.nom", " ", None),
        ];
        assert_eq!(nom_de_l_application("org.gnome.Cheese", &apps), "Cheese");
        assert_eq!(
            nom_de_l_application("org.gnome.Cheese.desktop", &apps),
            "Cheese"
        );
        assert_eq!(nom_de_l_application("sans.nom", &apps), "sans.nom");
        assert_eq!(nom_de_l_application("org.autre", &apps), "org.autre");
        assert_eq!(
            nom_de_l_application("", &apps),
            crate::i18n::tr("Une application")
        );
        let d = demande("T", "", "", &caméra());
        assert_eq!(
            icônes(&d, "org.gnome.Cheese", &apps),
            vec![
                "org.gnome.Cheese",
                "camera-web-symbolic",
                "dialog-password",
                "application-x-executable"
            ]
        );
        assert_eq!(
            icônes(&demande("T", "", "", &HashMap::new()), "", &apps),
            vec!["dialog-password", "application-x-executable"]
        );
    }

    /// La hauteur suit le corps et les choix, bornée.
    #[test]
    fn taille_de_la_carte() {
        let nue = demande("T", "", "", &HashMap::new());
        assert_eq!(taille(&nue), (LARGEUR, 150));
        let corps = demande("T", "", &"x".repeat(140), &HashMap::new());
        assert_eq!(taille(&corps).1, 150 + 12 + 34);
        let mut avec = nue.clone();
        avec.choix = vec![
            Choix {
                id: "c".into(),
                libellé: "C".into(),
                options: Vec::new(),
                initial: String::new(),
            },
            Choix {
                id: "l".into(),
                libellé: "L".into(),
                options: vec![("a".into(), "A".into()), ("b".into(), "B".into())],
                initial: String::new(),
            },
        ];
        assert_eq!(taille(&avec).1, 150 + 30 + 30 + 52);
        avec.choix[1].options = (0..40).map(|i| (i.to_string(), i.to_string())).collect();
        assert_eq!(taille(&avec).1, 640);
    }

    #[test]
    fn résumé_du_journal() {
        let d = demande("Allow X to Use the Camera?", "", "secret", &caméra());
        let r = résumé(&d);
        assert!(r.contains("Allow X to Use the Camera?"));
        assert!(r.contains("camera-web-symbolic"));
        assert!(!r.contains("secret"));
    }
}
