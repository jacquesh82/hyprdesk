//! Portail AppChooser (FDO.8, MLG-388) : la logique du choix d'application
//! (« Ouvrir avec ») que le socle `hyprdesk-portal` montre au thème de
//! hyprdesk, à la place de celui de GTK. Le frontend (`xdg-desktop-portal`,
//! portail OpenURI) appelle `org.freedesktop.impl.portal.AppChooser` avec
//! les applications qui ouvrent le type (`choices`) et la dernière choisie
//! (`last_choice`, qu'il tient dans le magasin de permissions,
//! `desktop-used-apps`).
//!
//! La liste suit celle du Coup d'œil (`quicklook::apps_for`) : l'application
//! par défaut du type en tête, les autres par nom ; la dernière choisie
//! passe devant. « Toujours ouvrir avec » écrit `hyprdesk-mimeapps.list`
//! (`apps::toujours_ouvrir_avec`), jamais le mimeapps.list commun.
//! Ce module ne parle pas au bus.

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

use crate::launch::AppInfo;

/// Interface du portail servie par le socle.
pub const APP_CHOOSER: &str = "org.freedesktop.impl.portal.AppChooser";

/// Réponses de la spec : choisi, annulé, abandonné.
pub const CHOISI: u32 = 0;
pub const ANNULÉ: u32 = 1;
pub const AUTRE: u32 = 2;

/// Une demande « Ouvrir avec », telle que la carte la montre.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Demande {
    /// La dernière application choisie pour ce type (`last_choice`).
    pub dernier: Option<String>,
    /// Le type du contenu (`content_type` : `image/png`,
    /// `x-scheme-handler/https`…).
    pub type_contenu: Option<String>,
    /// L'adresse ouverte (`uri`) et le nom du fichier (`filename`).
    pub uri: Option<String>,
    pub fichier: Option<String>,
    /// `modal` de la spec (vrai par défaut).
    pub modal: bool,
}

fn chaîne(options: &HashMap<String, OwnedValue>, clé: &str) -> Option<String> {
    match &**options.get(clé)? {
        Value::Str(s) if !s.as_str().trim().is_empty() => Some(s.as_str().trim().to_string()),
        _ => None,
    }
}

/// Un identifiant d'application sans `.desktop`.
pub fn sans_desktop(id: &str) -> &str {
    id.trim().trim_end_matches(".desktop")
}

/// La demande d'après les options de `ChooseApplication`.
pub fn demande(options: &HashMap<String, OwnedValue>) -> Demande {
    Demande {
        dernier: chaîne(options, "last_choice").map(|s| sans_desktop(&s).to_string()),
        type_contenu: chaîne(options, "content_type"),
        uri: chaîne(options, "uri"),
        fichier: chaîne(options, "filename"),
        modal: !matches!(options.get("modal").map(|v| &**v), Some(Value::Bool(false))),
    }
}

/// Le dernier segment d'une adresse, `%xx` décodés (`file:///a/b%20c.png`
/// → `b c.png`) ; l'adresse entière pour un schéma sans chemin
/// (`mailto:moi@exemple.fr`).
fn dernier_segment(uri: &str) -> String {
    let chemin = uri.split(['?', '#']).next().unwrap_or(uri);
    let segment = chemin
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    if segment.is_empty() || !chemin.contains('/') {
        return uri.to_string();
    }
    let octets = segment.as_bytes();
    let mut out = Vec::with_capacity(octets.len());
    let mut i = 0;
    while i < octets.len() {
        let hex = (octets[i] == b'%' && i + 2 < octets.len())
            .then(|| &octets[i + 1..i + 3])
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(b) = hex {
            out.push(b);
            i += 3;
        } else {
            out.push(octets[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Ce qui est ouvert, pour le titre de la carte : le nom du fichier, sinon
/// le dernier segment de l'adresse, sinon le type.
pub fn sujet(d: &Demande) -> Option<String> {
    if let Some(f) = &d.fichier {
        return Some(f.clone());
    }
    if let Some(u) = &d.uri {
        return Some(dernier_segment(u));
    }
    d.type_contenu.clone()
}

/// La liste de la carte : les applications de `choices` (installées et
/// présentes), dans l'ordre du Coup d'œil pour le type (`apps_for` :
/// l'application par défaut en tête, puis par nom), celles que le type ne
/// déclare pas ensuite, par nom ; sans `choices` utilisables, toutes celles
/// du type. La dernière choisie passe devant.
pub fn liste<'a>(
    choices: &[String],
    d: &Demande,
    apps: &'a [AppInfo],
    défaut: Option<&str>,
) -> Vec<&'a AppInfo> {
    let voulues: Vec<&str> = choices
        .iter()
        .map(|c| sans_desktop(c))
        .filter(|c| !c.is_empty())
        .collect();
    let du_type: Vec<&'a AppInfo> = match &d.type_contenu {
        Some(t) => crate::quicklook::apps_for(t, apps, défaut),
        None => Vec::new(),
    };
    let mut v: Vec<&'a AppInfo> = if voulues.is_empty() {
        du_type
    } else {
        let mut v: Vec<&'a AppInfo> = du_type
            .into_iter()
            .filter(|a| voulues.contains(&a.id.as_str()))
            .collect();
        let mut autres: Vec<&'a AppInfo> = apps
            .iter()
            .filter(|a| a.available && voulues.contains(&a.id.as_str()))
            .filter(|a| !v.iter().any(|b| b.id == a.id))
            .collect();
        autres.sort_by_key(|a| a.name.to_lowercase());
        autres.dedup_by(|a, b| a.id == b.id);
        v.extend(autres);
        if v.is_empty()
            && let Some(t) = &d.type_contenu
        {
            v = crate::quicklook::apps_for(t, apps, défaut);
        }
        v
    };
    if let Some(dernier) = d.dernier.as_deref()
        && let Some(i) = v.iter().position(|a| a.id == dernier)
    {
        let a = v.remove(i);
        v.insert(0, a);
    }
    v
}

/// La ligne choisie au départ : la première (la dernière choisie, sinon
/// l'application par défaut).
pub fn sélection_de_départ(liste: &[&AppInfo]) -> Option<usize> {
    (!liste.is_empty()).then_some(0)
}

/// La ligne suivante (ou précédente) au clavier, bornée à la liste.
pub fn déplacer(sélection: Option<usize>, pas: i32, longueur: usize) -> Option<usize> {
    if longueur == 0 {
        return None;
    }
    let i = sélection.map(|i| i as i64).unwrap_or(-1) + pas as i64;
    Some(i.clamp(0, longueur as i64 - 1) as usize)
}

/// La sélection gardée après `UpdateChoices` : la même application si elle
/// reste dans la liste, sinon la première.
pub fn garder_sélection(avant: Option<&str>, après: &[&AppInfo]) -> Option<usize> {
    let ids: Vec<&str> = après.iter().map(|a| a.id.as_str()).collect();
    garder_sélection_parmi(avant, &ids)
}

/// La même règle sur les seuls identifiants des lignes (la carte).
pub fn garder_sélection_parmi(avant: Option<&str>, ids: &[&str]) -> Option<usize> {
    avant
        .and_then(|id| ids.iter().position(|a| *a == id))
        .or_else(|| (!ids.is_empty()).then_some(0))
}

/// « Toujours ouvrir avec » se propose seulement pour un type connu.
pub fn toujours_possible(d: &Demande) -> bool {
    d.type_contenu
        .as_deref()
        .is_some_and(|t| t.contains('/') && t != "application/octet-stream")
}

/// La réponse d'une application choisie : `choice`, son identifiant sans
/// `.desktop` (le frontend l'ajoute pour la lancer), seul résultat rendu.
pub fn résultats(id: &str) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::new();
    let id = sans_desktop(id);
    if !id.is_empty()
        && let Ok(v) = OwnedValue::try_from(Value::from(id))
    {
        r.insert("choice".to_string(), v);
    }
    r
}

/// Largeur de la carte, hauteur d'une ligne de la liste et nombre de lignes
/// vues sans défiler.
pub const LARGEUR: u32 = 440;
pub const HAUTEUR_LIGNE: u32 = 40;
pub const VISIBLES: usize = 7;

/// La taille de la carte : l'en-tête, la liste (entre une et
/// [`VISIBLES`] lignes, le reste défile), la case « Toujours ouvrir avec »
/// quand elle se propose, les boutons.
pub fn taille(lignes: usize, toujours: bool) -> (u32, u32) {
    let vues = lignes.clamp(1, VISIBLES) as u32;
    let mut h = 96 + 8 + vues * HAUTEUR_LIGNE + 8 + 52;
    if toujours {
        h += 32;
    }
    (LARGEUR, h)
}

/// Le défilement relatif (0 en haut, 1 en bas) qui garde la ligne `i` d'une
/// liste de `n` lignes en vue : `i / (n − 1)` la laisse toujours dans la
/// fenêtre de la liste, quelle que soit sa hauteur.
pub fn défilement(i: usize, n: usize) -> f32 {
    if n <= 1 {
        0.0
    } else {
        (i.min(n - 1) as f32) / ((n - 1) as f32)
    }
}

/// Ce que le journal du socle dit d'une demande : le type et le nombre de
/// choix, jamais l'adresse ni le nom du fichier (ils peuvent être privés).
pub fn résumé(d: &Demande, choices: &[String]) -> String {
    format!(
        "type {}, {} choix, dernier {}",
        d.type_contenu.as_deref().unwrap_or("?"),
        choices.len(),
        d.dernier.as_deref().unwrap_or("aucun")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn réponse_choisie() {
        let r = résultats("org.gnome.Loupe.desktop");
        assert_eq!(
            String::try_from(r.get("choice").unwrap().try_clone().unwrap()).unwrap(),
            "org.gnome.Loupe"
        );
        assert_eq!(r.len(), 1);
        assert!(résultats(" ").is_empty());
    }

    #[test]
    fn taille_et_défilement() {
        let (l, une) = taille(0, false);
        assert_eq!(l, LARGEUR);
        assert_eq!(taille(1, false).1, une);
        assert_eq!(taille(3, false).1, une + 2 * HAUTEUR_LIGNE);
        // Au-delà de VISIBLES, la liste défile : la carte ne grandit plus.
        assert_eq!(taille(VISIBLES, false), taille(40, false));
        assert_eq!(taille(3, true).1, taille(3, false).1 + 32);
        assert_eq!(défilement(0, 0), 0.0);
        assert_eq!(défilement(0, 1), 0.0);
        assert_eq!(défilement(0, 9), 0.0);
        assert_eq!(défilement(8, 9), 1.0);
        assert_eq!(défilement(4, 9), 0.5);
        assert_eq!(défilement(20, 9), 1.0);
    }

    #[test]
    fn résumé_sans_adresse() {
        let d = Demande {
            type_contenu: Some("image/png".into()),
            uri: Some("file:///home/moi/secret.png".into()),
            fichier: Some("secret.png".into()),
            ..Demande::default()
        };
        let r = résumé(&d, &["gimp".into()]);
        assert!(r.contains("image/png") && r.contains("1 choix"), "{r}");
        assert!(!r.contains("secret"), "{r}");
    }

    fn ov<'a>(v: impl Into<Value<'a>>) -> OwnedValue {
        OwnedValue::try_from(v.into()).unwrap()
    }

    fn app(id: &str, name: &str, mimes: &[&str]) -> AppInfo {
        AppInfo {
            generic_name: None,
            keywords: Vec::new(),
            program: None,
            id: id.into(),
            name: name.into(),
            icon: Some(id.into()),
            wm_class: None,
            mime_types: mimes.iter().map(|m| m.to_string()).collect(),
            categories: Vec::new(),
            available: true,
        }
    }

    fn apps() -> Vec<AppInfo> {
        vec![
            app("org.gnome.Loupe", "Loupe", &["image/png"]),
            app("gimp", "GIMP", &["image/png", "image/jpeg"]),
            app(
                "firefox",
                "Firefox",
                &["text/html", "x-scheme-handler/https"],
            ),
            app("brave-browser", "Brave", &["x-scheme-handler/https"]),
            app("feh", "feh", &["image/*"]),
            AppInfo {
                generic_name: None,
                keywords: Vec::new(),
                program: None,
                available: false,
                ..app("absente", "Absente", &["image/png"])
            },
        ]
    }

    fn ids(v: &[&AppInfo]) -> Vec<String> {
        v.iter().map(|a| a.id.clone()).collect()
    }

    #[test]
    fn options_décodées() {
        let mut o = HashMap::new();
        o.insert("last_choice".into(), ov("gimp.desktop"));
        o.insert("content_type".into(), ov("image/png"));
        o.insert("filename".into(), ov("photo.png"));
        o.insert("uri".into(), ov("file:///tmp/photo.png"));
        o.insert("activation_token".into(), ov("jeton"));
        let d = demande(&o);
        assert_eq!(d.dernier.as_deref(), Some("gimp"));
        assert_eq!(d.type_contenu.as_deref(), Some("image/png"));
        assert_eq!(d.fichier.as_deref(), Some("photo.png"));
        assert!(d.modal);
        let mut o = HashMap::new();
        o.insert("modal".into(), ov(false));
        o.insert("last_choice".into(), ov(""));
        let d = demande(&o);
        assert!(!d.modal);
        assert_eq!(d.dernier, None);
        assert_eq!(
            demande(&HashMap::new()),
            Demande {
                modal: true,
                ..Demande::default()
            }
        );
    }

    #[test]
    fn sujet_de_la_carte() {
        let d = |f: Option<&str>, u: Option<&str>, t: Option<&str>| Demande {
            fichier: f.map(String::from),
            uri: u.map(String::from),
            type_contenu: t.map(String::from),
            ..Demande::default()
        };
        assert_eq!(
            sujet(&d(Some("a.png"), Some("file:///x/b.png"), None)).as_deref(),
            Some("a.png")
        );
        assert_eq!(
            sujet(&d(
                None,
                Some("file:///x/vacances%20%C3%A9t%C3%A9.png"),
                None
            ))
            .as_deref(),
            Some("vacances été.png")
        );
        assert_eq!(
            sujet(&d(None, Some("https://exemple.fr/page/?q=1"), None)).as_deref(),
            Some("page")
        );
        assert_eq!(
            sujet(&d(None, Some("mailto:moi@exemple.fr"), None)).as_deref(),
            Some("mailto:moi@exemple.fr")
        );
        assert_eq!(
            sujet(&d(None, Some("https://exemple.fr/a%2"), None)).as_deref(),
            Some("a%2")
        );
        assert_eq!(
            sujet(&d(None, None, Some("image/png"))).as_deref(),
            Some("image/png")
        );
        assert_eq!(sujet(&Demande::default()), None);
    }

    /// Les `choices` du frontend dans l'ordre du Coup d'œil : défaut en
    /// tête, puis par nom ; une application que le type ne déclare pas
    /// ensuite ; l'absente et l'inconnue écartées.
    #[test]
    fn liste_dans_l_ordre_du_coup_d_oeil() {
        let a = apps();
        let d = Demande {
            type_contenu: Some("image/png".into()),
            ..Demande::default()
        };
        let choices: Vec<String> = [
            "org.gnome.Loupe.desktop",
            "gimp",
            "feh",
            "firefox",
            "absente",
            "inconnue",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            ids(&liste(&choices, &d, &a, Some("org.gnome.Loupe.desktop"))),
            vec!["org.gnome.Loupe", "feh", "gimp", "firefox"]
        );
        // La dernière choisie passe devant.
        let d2 = Demande {
            dernier: Some("gimp".into()),
            ..d.clone()
        };
        assert_eq!(
            ids(&liste(&choices, &d2, &a, Some("org.gnome.Loupe"))),
            vec!["gimp", "org.gnome.Loupe", "feh", "firefox"]
        );
        // Une dernière choisie absente de la liste ne change rien.
        let d3 = Demande {
            dernier: Some("absente".into()),
            ..d.clone()
        };
        assert_eq!(
            ids(&liste(&choices, &d3, &a, None)),
            vec!["feh", "gimp", "org.gnome.Loupe", "firefox"]
        );
    }

    /// Sans `choices`, ou aucun installé : toutes celles du type ; sans type
    /// ni choix : rien.
    #[test]
    fn liste_de_repli() {
        let a = apps();
        let d = Demande {
            type_contenu: Some("x-scheme-handler/https".into()),
            ..Demande::default()
        };
        assert_eq!(
            ids(&liste(&[], &d, &a, Some("firefox"))),
            vec!["firefox", "brave-browser"]
        );
        assert_eq!(
            ids(&liste(&["inconnue".into()], &d, &a, None)),
            vec!["brave-browser", "firefox"]
        );
        assert!(liste(&[], &Demande::default(), &a, None).is_empty());
        // Sans type : les choix seuls, par nom.
        assert_eq!(
            ids(&liste(
                &["gimp".into(), "feh".into()],
                &Demande::default(),
                &a,
                None
            )),
            vec!["feh", "gimp"]
        );
    }

    #[test]
    fn sélection_au_clavier() {
        assert_eq!(déplacer(None, 1, 3), Some(0));
        assert_eq!(déplacer(Some(0), 1, 3), Some(1));
        assert_eq!(déplacer(Some(2), 1, 3), Some(2));
        assert_eq!(déplacer(Some(0), -1, 3), Some(0));
        assert_eq!(déplacer(Some(1), 0, 0), None);
        let a = apps();
        let l: Vec<&AppInfo> = a.iter().take(3).collect();
        assert_eq!(sélection_de_départ(&l), Some(0));
        assert_eq!(sélection_de_départ(&[]), None);
        assert_eq!(garder_sélection(Some("firefox"), &l), Some(2));
        assert_eq!(garder_sélection(Some("partie"), &l), Some(0));
        assert_eq!(garder_sélection(None, &[]), None);
        assert_eq!(garder_sélection_parmi(Some("b"), &["a", "b"]), Some(1));
        assert_eq!(garder_sélection_parmi(Some("z"), &["a", "b"]), Some(0));
        assert_eq!(garder_sélection_parmi(Some("a"), &[]), None);
    }

    #[test]
    fn toujours_selon_le_type() {
        let d = |t: Option<&str>| Demande {
            type_contenu: t.map(String::from),
            ..Demande::default()
        };
        assert!(toujours_possible(&d(Some("image/png"))));
        assert!(toujours_possible(&d(Some("x-scheme-handler/mailto"))));
        assert!(!toujours_possible(&d(Some("application/octet-stream"))));
        assert!(!toujours_possible(&d(Some("inconnu"))));
        assert!(!toujours_possible(&d(None)));
    }
}
