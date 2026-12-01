//! Portail Print (FDO.28, MLG-425) : la logique de l'impression demandée par
//! une application, que le socle `hyprdesk-portal` sert avec la boîte
//! d'impression de hyprdesk et envoie à CUPS ([`crate::cups`]).
//!
//! Le chemin d'une application GTK (`GtkPrintOperation` par le portail) :
//! `PreparePrint` ouvre la boîte et rend les réglages au format de
//! `GtkPrintSettings` et `GtkPageSetup` ([`résultats`]) avec un jeton ;
//! l'application rend alors elle-même le document — les seules pages
//! choisies — puis appelle `Print` avec ce jeton et le fichier rendu, envoyé
//! à CUPS sans nouvelle boîte. Sans jeton, `Print` ouvre la boîte sur le
//! fichier reçu, et CUPS applique alors la plage de pages ([`options_lp`]).
//!
//! Ce module ne parle pas au bus et ne lance rien : il lit les options et
//! les réglages reçus, forme le choix de départ de la boîte, le traduit en
//! réglages GTK et en options de `lp`, et tient les jetons.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use zbus::zvariant::{OwnedValue, Value};

use crate::cups::{Format, Imprimante, Marges};

/// Interface du portail servie par le socle.
pub const PRINT: &str = "org.freedesktop.impl.portal.Print";

/// Réponse « imprimé » (ou réglages rendus).
pub const OK: u32 = 0;
/// Réponse « annulé » : Annuler, Échap, la fenêtre fermée, ou rien à
/// imprimer faute de CUPS.
pub const ANNULÉ: u32 = 1;
/// Réponse « autre » : la demande abandonnée par l'application, l'envoi
/// refusé par CUPS.
pub const AUTRE: u32 = 2;

/// Durée de validité d'un jeton : une heure (une application peut rendre
/// longtemps un gros document entre `PreparePrint` et `Print`).
pub const DURÉE_DU_JETON: Duration = Duration::from_secs(3600);

fn chaîne(m: &HashMap<String, OwnedValue>, clé: &str) -> Option<String> {
    match m.get(clé).map(|v| &**v) {
        Some(Value::Str(s)) => Some(s.as_str().to_string()),
        _ => None,
    }
}

fn booléen(m: &HashMap<String, OwnedValue>, clé: &str) -> Option<bool> {
    match m.get(clé).map(|v| &**v) {
        Some(Value::Bool(b)) => Some(*b),
        _ => None,
    }
}

fn nombre(m: &HashMap<String, OwnedValue>, clé: &str) -> Option<f64> {
    match m.get(clé).map(|v| &**v) {
        Some(Value::F64(d)) => Some(*d),
        Some(Value::Str(s)) => s.as_str().trim().parse().ok(),
        _ => None,
    }
}

/// Les options d'une demande (`PreparePrint` ou `Print`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Options {
    /// `accept_label`, tel quel (soulignés mnémoniques compris).
    pub libellé: Option<String>,
    /// `supported_output_file_formats` (vide : tous).
    pub formats_de_sortie: Vec<String>,
    /// `has_current_page` : « Page actuelle » a un sens.
    pub page_actuelle: bool,
    /// `has_selected_pages` : « Sélection » a un sens.
    pub sélection: bool,
    /// `token` d'un `PreparePrint` précédent (`Print`).
    pub jeton: Option<u32>,
}

/// Lit les options reçues ; une clé d'un autre type est ignorée.
pub fn options_de(o: &HashMap<String, OwnedValue>) -> Options {
    let formats = match o.get("supported_output_file_formats").map(|v| &**v) {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| match v {
                Value::Str(s) => Some(s.as_str().to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let jeton = match o.get("token").map(|v| &**v) {
        Some(Value::U32(t)) => Some(*t),
        _ => None,
    };
    Options {
        libellé: chaîne(o, "accept_label").filter(|s| !s.trim().is_empty()),
        formats_de_sortie: formats,
        page_actuelle: booléen(o, "has_current_page").unwrap_or(false),
        sélection: booléen(o, "has_selected_pages").unwrap_or(false),
        jeton,
    }
}

/// Le texte du bouton d'acceptation : `accept_label` sans ses soulignés
/// mnémoniques (`_Imprimer` → `Imprimer`, `__` → `_`), sinon « Imprimer ».
pub fn libellé_d_acceptation(o: &Options) -> String {
    match &o.libellé {
        None => crate::i18n::tr("Imprimer").to_string(),
        Some(l) => {
            let mut s = String::new();
            let mut c = l.chars().peekable();
            while let Some(x) = c.next() {
                if x == '_' {
                    if c.peek() == Some(&'_') {
                        s.push('_');
                        c.next();
                    }
                } else {
                    s.push(x);
                }
            }
            s
        }
    }
}

/// Les pages à imprimer (`print-pages`, `page-ranges`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pages {
    Toutes,
    /// La page affichée par l'application (`has_current_page`).
    Actuelle,
    /// Les pages choisies dans l'application (`has_selected_pages`).
    Sélection,
    /// Des plages, numérotées à partir de 1, bornes comprises, triées et
    /// fusionnées ([`plages_lues`]).
    Plages(Vec<(u32, u32)>),
}

/// Les feuilles d'un jeu (`page-set`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jeu {
    Toutes,
    Paires,
    Impaires,
}

/// Le recto verso (`duplex` de GTK, `sides` de CUPS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RectoVerso {
    Recto,
    /// Reliure sur le bord long (`vertical` chez GTK, comme son dorsal CUPS
    /// : `DuplexNoTumble`).
    BordLong,
    /// Reliure sur le bord court (`horizontal`, `DuplexTumble`).
    BordCourt,
}

impl RectoVerso {
    pub fn gtk(self) -> &'static str {
        match self {
            RectoVerso::Recto => "simplex",
            RectoVerso::BordLong => "vertical",
            RectoVerso::BordCourt => "horizontal",
        }
    }

    pub fn cups(self) -> &'static str {
        match self {
            RectoVerso::Recto => "one-sided",
            RectoVerso::BordLong => "two-sided-long-edge",
            RectoVerso::BordCourt => "two-sided-short-edge",
        }
    }

    fn de_gtk(s: &str) -> Option<Self> {
        match s {
            "simplex" => Some(RectoVerso::Recto),
            "vertical" => Some(RectoVerso::BordLong),
            "horizontal" => Some(RectoVerso::BordCourt),
            _ => None,
        }
    }
}

/// L'orientation de la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Paysage,
    PortraitInversé,
    PaysageInversé,
}

impl Orientation {
    /// Valeur de `settings` (`reverse_landscape`, souligné).
    pub fn réglage(self) -> &'static str {
        match self {
            Orientation::Portrait => "portrait",
            Orientation::Paysage => "landscape",
            Orientation::PortraitInversé => "reverse_portrait",
            Orientation::PaysageInversé => "reverse_landscape",
        }
    }

    /// Valeur de `page-setup` (`reverse-landscape`, tiret).
    pub fn mise_en_page(self) -> &'static str {
        match self {
            Orientation::Portrait => "portrait",
            Orientation::Paysage => "landscape",
            Orientation::PortraitInversé => "reverse-portrait",
            Orientation::PaysageInversé => "reverse-landscape",
        }
    }

    /// `orientation-requested` d'IPP (enum 3 à 6).
    pub fn ipp(self) -> u32 {
        match self {
            Orientation::Portrait => 3,
            Orientation::Paysage => 4,
            Orientation::PaysageInversé => 5,
            Orientation::PortraitInversé => 6,
        }
    }

    /// Lit l'une ou l'autre forme (souligné ou tiret).
    pub fn de(s: &str) -> Option<Self> {
        match s.replace('-', "_").as_str() {
            "portrait" => Some(Orientation::Portrait),
            "landscape" => Some(Orientation::Paysage),
            "reverse_portrait" => Some(Orientation::PortraitInversé),
            "reverse_landscape" => Some(Orientation::PaysageInversé),
            _ => None,
        }
    }

    /// La feuille est vue en largeur.
    pub fn en_largeur(self) -> bool {
        matches!(self, Orientation::Paysage | Orientation::PaysageInversé)
    }
}

/// Ce que l'utilisateur a choisi dans la boîte.
#[derive(Debug, Clone, PartialEq)]
pub struct Choix {
    /// La file de CUPS.
    pub imprimante: String,
    pub copies: u32,
    pub assembler: bool,
    pub inverser: bool,
    pub pages: Pages,
    pub jeu: Jeu,
    pub recto_verso: RectoVerso,
    pub orientation: Orientation,
    pub format: Format,
    pub couleur: bool,
    pub par_feuille: u32,
    /// Échelle, en pour cent.
    pub échelle: f64,
}

/// Le format A4, quand ni l'application ni la file n'en disent un.
pub fn a4() -> Format {
    crate::cups::format_pwg("iso_a4_210x297mm").expect("nom PWG de l'A4")
}

/// Le format de la file qui correspond à celui reçu de l'application : par
/// son nom GTK (`iso_a4`), sinon par ses dimensions (à 1 mm près, dans un
/// sens ou dans l'autre), en préférant une variante avec marges.
fn format_reçu(p: &Imprimante, nom: Option<&str>, dims: Option<(f64, f64)>) -> Option<Format> {
    if let Some(n) = nom
        && let Some(f) = p.format(n)
    {
        return Some(f.clone());
    }
    let (l, h) = dims?;
    let proche = |f: &&Format| {
        ((f.largeur_mm - l).abs() <= 1.0 && (f.hauteur_mm - h).abs() <= 1.0)
            || ((f.largeur_mm - h).abs() <= 1.0 && (f.hauteur_mm - l).abs() <= 1.0)
    };
    let mut candidats: Vec<&Format> = p.formats.iter().filter(proche).collect();
    candidats.sort_by_key(|f| f.sans_marge);
    candidats.first().map(|f| (*f).clone())
}

/// Le format par défaut d'une file : `media-default`, sinon l'A4 qu'elle
/// connaît, sinon son premier, sinon l'A4.
fn format_de_la_file(p: &Imprimante) -> Format {
    p.format_défaut
        .as_deref()
        .and_then(|d| p.format(d))
        .or_else(|| p.format("iso_a4"))
        .or_else(|| p.formats.first())
        .cloned()
        .unwrap_or_else(a4)
}

/// Le choix de départ de la boîte : les réglages reçus de l'application
/// (sa dernière impression, `printer` compris), adaptés à la file ; la
/// file par défaut sinon. `None` sans aucune file.
pub fn choix_de_départ(
    settings: &HashMap<String, OwnedValue>,
    page_setup: &HashMap<String, OwnedValue>,
    imprimantes: &[Imprimante],
    défaut: Option<&str>,
    options: &Options,
) -> Option<Choix> {
    let voulue = chaîne(settings, "printer");
    let p = voulue
        .as_deref()
        .and_then(|n| imprimantes.iter().find(|p| p.nom == n))
        .or_else(|| défaut.and_then(|n| imprimantes.iter().find(|p| p.nom == n)))
        .or_else(|| imprimantes.first())?;
    let nom_reçu = chaîne(page_setup, "Name").or_else(|| chaîne(settings, "paper-format"));
    let dims = nombre(page_setup, "Width")
        .zip(nombre(page_setup, "Height"))
        .or_else(|| nombre(settings, "paper-width").zip(nombre(settings, "paper-height")));
    let format = format_reçu(p, nom_reçu.as_deref(), dims).unwrap_or_else(|| format_de_la_file(p));
    let vrai =
        |clé: &str, défaut: bool| chaîne(settings, clé).map(|v| v == "true").unwrap_or(défaut);
    let pages = match chaîne(settings, "print-pages").as_deref() {
        Some("ranges") => chaîne(settings, "page-ranges")
            .and_then(|r| plages_de_gtk(&r))
            .map(Pages::Plages)
            .unwrap_or(Pages::Toutes),
        Some("current") if options.page_actuelle => Pages::Actuelle,
        Some("selection") if options.sélection => Pages::Sélection,
        _ => Pages::Toutes,
    };
    let jeu = match chaîne(settings, "page-set").as_deref() {
        Some("even") => Jeu::Paires,
        Some("odd") => Jeu::Impaires,
        _ => Jeu::Toutes,
    };
    let orientation = chaîne(settings, "orientation")
        .or_else(|| chaîne(page_setup, "Orientation"))
        .and_then(|o| Orientation::de(&o))
        .unwrap_or(Orientation::Portrait);
    let copies = chaîne(settings, "n-copies")
        .and_then(|n| n.trim().parse::<u32>().ok())
        .unwrap_or(1);
    let c = Choix {
        imprimante: p.nom.clone(),
        copies,
        assembler: vrai("collate", true),
        inverser: vrai("reverse", false),
        pages,
        jeu,
        recto_verso: chaîne(settings, "duplex")
            .and_then(|d| RectoVerso::de_gtk(&d))
            .unwrap_or(RectoVerso::Recto),
        orientation,
        format,
        couleur: chaîne(settings, "use-color")
            .map(|v| v == "true")
            .unwrap_or(p.couleur_défaut),
        par_feuille: chaîne(settings, "number-up")
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(1),
        échelle: chaîne(settings, "scale")
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|s| s.is_finite())
            .unwrap_or(100.0),
    };
    Some(adapter(c, p))
}

/// Le choix ramené à ce que la file sait faire (changement de file dans la
/// boîte, réglages reçus) : format retrouvé par nom ou dimensions, recto
/// verso retiré sans `two-sided`, couleur forcée sans choix, pages par
/// feuille connues, copies et échelle bornées.
pub fn adapter(mut c: Choix, p: &Imprimante) -> Choix {
    let gardé = format_reçu(
        p,
        Some(&c.format.pwg),
        Some((c.format.largeur_mm, c.format.hauteur_mm)),
    );
    c.format = gardé.unwrap_or_else(|| format_de_la_file(p));
    if !p.recto_verso() {
        c.recto_verso = RectoVerso::Recto;
    }
    if !p.couleur_au_choix {
        c.couleur = p.couleur_défaut;
    }
    if !p.par_feuille.contains(&c.par_feuille) {
        c.par_feuille = 1;
    }
    c.copies = c.copies.clamp(1, p.copies_max.max(1));
    c.échelle = c.échelle.clamp(1.0, 1000.0);
    c.imprimante = p.nom.clone();
    c
}

/// Trie et fusionne des plages (bornes comprises) qui se touchent.
fn fusionner(mut v: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    v.sort();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (a, b) in v {
        match out.last_mut() {
            Some(d) if a <= d.1.saturating_add(1) => d.1 = d.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Plages saisies dans la boîte, numérotées à partir de 1 (`1-3, 5`) ;
/// `None` pour une saisie vide ou fautive (zéro, borne inversée, texte).
pub fn plages_lues(texte: &str) -> Option<Vec<(u32, u32)>> {
    let mut v = Vec::new();
    for morceau in texte.split([',', ';']) {
        let m = morceau.trim();
        if m.is_empty() {
            continue;
        }
        let (a, b) = match m.split_once('-') {
            Some((a, b)) => (a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?),
            None => {
                let n = m.parse::<u32>().ok()?;
                (n, n)
            }
        };
        if a == 0 || b < a {
            return None;
        }
        v.push((a, b));
    }
    (!v.is_empty()).then(|| fusionner(v))
}

/// Le texte d'une plage pour la boîte (`1-3, 5`).
pub fn texte_des_plages(v: &[(u32, u32)]) -> String {
    v.iter()
        .map(|&(a, b)| {
            if a == b {
                a.to_string()
            } else {
                format!("{a}-{b}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `page-ranges` de GTK, numéroté à partir de 0 (`0-2,4`) → plages à partir
/// de 1.
pub fn plages_de_gtk(texte: &str) -> Option<Vec<(u32, u32)>> {
    let mut v = Vec::new();
    for m in texte.split(',') {
        let m = m.trim();
        if m.is_empty() {
            continue;
        }
        let (a, b) = match m.split_once('-') {
            Some((a, b)) => (a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?),
            None => {
                let n = m.parse::<u32>().ok()?;
                (n, n)
            }
        };
        if b < a {
            return None;
        }
        v.push((a + 1, b + 1));
    }
    (!v.is_empty()).then(|| fusionner(v))
}

/// Plages → `page-ranges` de GTK (à partir de 0).
pub fn plages_gtk(v: &[(u32, u32)]) -> String {
    v.iter()
        .map(|&(a, b)| {
            let (a, b) = (a.saturating_sub(1), b.saturating_sub(1));
            if a == b {
                a.to_string()
            } else {
                format!("{a}-{b}")
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Plages → `page-ranges` de CUPS (à partir de 1).
pub fn plages_cups(v: &[(u32, u32)]) -> String {
    v.iter()
        .map(|&(a, b)| {
            if a == b {
                a.to_string()
            } else {
                format!("{a}-{b}")
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn valeur(v: Value<'_>) -> OwnedValue {
    OwnedValue::try_from(v).expect("valeur simple")
}

/// Nombre sans décimale inutile, point décimal (format de GTK).
fn décimal(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `settings` rendus à l'application : le format de `GtkPrintSettings`,
/// toutes les valeurs en chaînes.
pub fn réglages(c: &Choix) -> HashMap<String, OwnedValue> {
    let mut r: Vec<(&str, String)> = vec![
        ("printer", c.imprimante.clone()),
        ("n-copies", c.copies.to_string()),
        ("collate", c.assembler.to_string()),
        ("reverse", c.inverser.to_string()),
        ("duplex", c.recto_verso.gtk().to_string()),
        ("orientation", c.orientation.réglage().to_string()),
        ("paper-format", c.format.nom.clone()),
        ("paper-width", décimal(c.format.largeur_mm)),
        ("paper-height", décimal(c.format.hauteur_mm)),
        ("use-color", c.couleur.to_string()),
        ("number-up", c.par_feuille.to_string()),
        ("scale", décimal(c.échelle)),
        (
            "page-set",
            match c.jeu {
                Jeu::Toutes => "all",
                Jeu::Paires => "even",
                Jeu::Impaires => "odd",
            }
            .to_string(),
        ),
    ];
    match &c.pages {
        Pages::Toutes => r.push(("print-pages", "all".into())),
        Pages::Actuelle => r.push(("print-pages", "current".into())),
        Pages::Sélection => r.push(("print-pages", "selection".into())),
        Pages::Plages(v) => {
            r.push(("print-pages", "ranges".into()));
            r.push(("page-ranges", plages_gtk(v)));
        }
    }
    r.into_iter()
        .map(|(k, v)| (k.to_string(), valeur(Value::from(v))))
        .collect()
}

/// `page-setup` rendu à l'application : le format de `GtkPageSetup`
/// (papier nommé par son nom GTK, dimensions et marges en millimètres, le
/// papier toujours en portrait, l'orientation à part).
pub fn mise_en_page(c: &Choix, marges: Marges) -> HashMap<String, OwnedValue> {
    let (l, h) = (
        c.format.largeur_mm.min(c.format.hauteur_mm),
        c.format.largeur_mm.max(c.format.hauteur_mm),
    );
    let mut r: HashMap<String, OwnedValue> = HashMap::new();
    for (k, v) in [
        ("Name", c.format.nom.clone()),
        (
            "DisplayName",
            c.format.nom_court().unwrap_or_else(|| c.format.libellé()),
        ),
        ("Orientation", c.orientation.mise_en_page().to_string()),
    ] {
        r.insert(k.to_string(), valeur(Value::from(v)));
    }
    let marges = if c.format.sans_marge {
        Marges {
            haut: 0.0,
            bas: 0.0,
            gauche: 0.0,
            droite: 0.0,
        }
    } else {
        marges
    };
    for (k, v) in [
        ("Width", l),
        ("Height", h),
        ("MarginTop", marges.haut),
        ("MarginBottom", marges.bas),
        ("MarginLeft", marges.gauche),
        ("MarginRight", marges.droite),
    ] {
        r.insert(k.to_string(), valeur(Value::from(v)));
    }
    r
}

/// Résultats de `PreparePrint` : `settings`, `page-setup`, `token`.
pub fn résultats(c: &Choix, marges: Marges, jeton: u32) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::new();
    r.insert("settings".to_string(), valeur(Value::from(réglages(c))));
    r.insert(
        "page-setup".to_string(),
        valeur(Value::from(mise_en_page(c, marges))),
    );
    r.insert("token".to_string(), valeur(Value::from(jeton)));
    r
}

/// Les options de `lp` (`-o clé=valeur`) d'un choix ; les copies passent par
/// `-n` ([`crate::cups::arguments_lp`]).
///
/// `avec_jeton` : le fichier vient d'une application qui l'a rendu après
/// `PreparePrint` — elle n'y a mis que les pages choisies, chacune dans son
/// orientation : ni `page-ranges` ni `orientation-requested` ne sont repassés
/// à CUPS (sinon la sélection et la rotation se feraient deux fois). Sans
/// jeton, le fichier est entier : CUPS les applique.
pub fn options_lp(c: &Choix, p: &Imprimante, avec_jeton: bool) -> Vec<(String, String)> {
    let mut o: Vec<(String, String)> = vec![("media".into(), c.format.pwg.clone())];
    if !p.côtés.is_empty() {
        o.push(("sides".into(), c.recto_verso.cups().into()));
    }
    if p.couleur_au_choix {
        o.push((
            "print-color-mode".into(),
            if c.couleur { "color" } else { "monochrome" }.into(),
        ));
    }
    if c.copies > 1 {
        o.push(("collate".into(), c.assembler.to_string()));
    }
    if c.inverser {
        o.push(("outputorder".into(), "reverse".into()));
    }
    match c.jeu {
        Jeu::Toutes => {}
        Jeu::Paires => o.push(("page-set".into(), "even".into())),
        Jeu::Impaires => o.push(("page-set".into(), "odd".into())),
    }
    if c.par_feuille > 1 {
        o.push(("number-up".into(), c.par_feuille.to_string()));
    }
    if !avec_jeton {
        if c.orientation != Orientation::Portrait {
            o.push((
                "orientation-requested".into(),
                c.orientation.ipp().to_string(),
            ));
        }
        if let Pages::Plages(v) = &c.pages {
            o.push(("page-ranges".into(), plages_cups(v)));
        }
    }
    o
}

/// Les jetons rendus par `PreparePrint` : chacun garde le choix de la boîte
/// jusqu'au `Print` qui le présente, une seule fois, une heure au plus.
#[derive(Debug, Default)]
pub struct Jetons {
    dernier: u32,
    tenus: HashMap<u32, (Choix, Instant)>,
}

impl Jetons {
    /// Un jeton neuf pour `c` (jamais 0) ; les jetons expirés sont oubliés.
    pub fn donner(&mut self, c: Choix, maintenant: Instant) -> u32 {
        self.tenus
            .retain(|_, (_, t)| maintenant.duration_since(*t) < DURÉE_DU_JETON);
        loop {
            self.dernier = self.dernier.wrapping_add(1);
            if self.dernier != 0 && !self.tenus.contains_key(&self.dernier) {
                break;
            }
        }
        self.tenus.insert(self.dernier, (c, maintenant));
        self.dernier
    }

    /// Le choix du jeton, retiré : `None` s'il est inconnu, déjà servi ou
    /// expiré.
    pub fn prendre(&mut self, jeton: u32, maintenant: Instant) -> Option<Choix> {
        let (c, t) = self.tenus.remove(&jeton)?;
        (maintenant.duration_since(t) < DURÉE_DU_JETON).then_some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[(&str, &str)]) -> HashMap<String, OwnedValue> {
        v.iter()
            .map(|(k, x)| (k.to_string(), valeur(Value::from(x.to_string()))))
            .collect()
    }

    fn file(nom: &str, recto_verso: bool) -> Imprimante {
        let formats = [
            "iso_a4_210x297mm",
            "om_a4.fb_210x297mm",
            "iso_a5_148x210mm",
            "na_letter_8.5x11in",
        ]
        .iter()
        .filter_map(|f| crate::cups::format_pwg(f))
        .collect();
        Imprimante {
            nom: nom.into(),
            description: nom.into(),
            lieu: String::new(),
            modèle: String::new(),
            état: crate::cups::ÉtatFile::Repos,
            raisons: Vec::new(),
            message: String::new(),
            accepte: true,
            formats,
            format_défaut: Some("na_letter_8.5x11in".into()),
            marges: Marges::default(),
            côtés: if recto_verso {
                vec![
                    "one-sided".into(),
                    "two-sided-long-edge".into(),
                    "two-sided-short-edge".into(),
                ]
            } else {
                vec!["one-sided".into()]
            },
            couleur_au_choix: true,
            couleur_défaut: true,
            encres: Vec::new(),
            adresse: String::new(),
            copies_max: 99,
            par_feuille: vec![1, 2, 4],
        }
    }

    fn texte(m: &HashMap<String, OwnedValue>, k: &str) -> String {
        chaîne(m, k).unwrap_or_else(|| panic!("{k} absent"))
    }

    #[test]
    fn options_lues() {
        let mut o = s(&[("accept_label", "_Exporter")]);
        o.insert("has_current_page".into(), valeur(Value::from(true)));
        o.insert("token".into(), valeur(Value::from(7u32)));
        o.insert(
            "supported_output_file_formats".into(),
            valeur(Value::from(vec!["pdf".to_string(), "ps".to_string()])),
        );
        let o = options_de(&o);
        assert!(o.page_actuelle && !o.sélection);
        assert_eq!(o.jeton, Some(7));
        assert_eq!(o.formats_de_sortie, vec!["pdf", "ps"]);
        assert_eq!(libellé_d_acceptation(&o), "Exporter");
        let o = options_de(&s(&[("accept_label", "Mise__en_page"), ("token", "7")]));
        assert_eq!(libellé_d_acceptation(&o), "Mise_enpage");
        assert_eq!(o.jeton, None, "un jeton qui n'est pas un u est ignoré");
        assert_eq!(libellé_d_acceptation(&Options::default()), "Imprimer");
    }

    #[test]
    fn plages() {
        assert_eq!(plages_lues("1-3, 5"), Some(vec![(1, 3), (5, 5)]));
        assert_eq!(plages_lues(" 7 ; 2-3,4 ,1"), Some(vec![(1, 4), (7, 7)]));
        for faux in ["", " , ", "0", "3-1", "a", "1-", "-2", "1-2-3"] {
            assert_eq!(plages_lues(faux), None, "{faux:?}");
        }
        let v = vec![(1, 3), (5, 5), (9, 12)];
        assert_eq!(texte_des_plages(&v), "1-3, 5, 9-12");
        assert_eq!(plages_gtk(&v), "0-2,4,8-11");
        assert_eq!(plages_cups(&v), "1-3,5,9-12");
        // Aller-retour par la forme de GTK (à partir de 0, celle de la spec).
        assert_eq!(plages_de_gtk("0-2,4,8-11"), Some(v));
        assert_eq!(plages_de_gtk("0"), Some(vec![(1, 1)]));
        assert_eq!(plages_de_gtk("2-1"), None);
    }

    #[test]
    fn départ_sans_réglages() {
        let files = vec![file("Bureau", false), file("Salon", true)];
        let c = choix_de_départ(
            &HashMap::new(),
            &HashMap::new(),
            &files,
            Some("Salon"),
            &Options::default(),
        )
        .unwrap();
        assert_eq!(c.imprimante, "Salon");
        // Le format par défaut de la file.
        assert_eq!(c.format.pwg, "na_letter_8.5x11in");
        assert_eq!((c.copies, c.assembler, c.inverser), (1, true, false));
        assert_eq!(
            (c.pages, c.jeu, c.recto_verso),
            (Pages::Toutes, Jeu::Toutes, RectoVerso::Recto)
        );
        assert_eq!(
            (c.orientation, c.couleur, c.par_feuille, c.échelle),
            (Orientation::Portrait, true, 1, 100.0)
        );
        // Défaut inconnu : la première file ; aucune file : rien.
        let c = choix_de_départ(
            &HashMap::new(),
            &HashMap::new(),
            &files,
            Some("Partie"),
            &Options::default(),
        )
        .unwrap();
        assert_eq!(c.imprimante, "Bureau");
        assert_eq!(
            choix_de_départ(
                &HashMap::new(),
                &HashMap::new(),
                &[],
                None,
                &Options::default()
            ),
            None
        );
    }

    #[test]
    fn départ_depuis_la_dernière_impression() {
        let files = vec![file("Bureau", false), file("Salon", true)];
        let r = s(&[
            ("printer", "Bureau"),
            ("n-copies", "3"),
            ("collate", "false"),
            ("reverse", "true"),
            ("duplex", "vertical"),
            ("orientation", "reverse_landscape"),
            ("use-color", "false"),
            ("number-up", "4"),
            ("print-pages", "ranges"),
            ("page-ranges", "0-1,5"),
            ("page-set", "odd"),
            ("scale", "90"),
        ]);
        let mut ps = HashMap::new();
        ps.insert("Name".to_string(), valeur(Value::from("iso_a5")));
        ps.insert("Width".to_string(), valeur(Value::from(148.0)));
        ps.insert("Height".to_string(), valeur(Value::from(210.0)));
        let c = choix_de_départ(&r, &ps, &files, Some("Salon"), &Options::default()).unwrap();
        assert_eq!(c.imprimante, "Bureau");
        assert_eq!(c.format.pwg, "iso_a5_148x210mm");
        assert_eq!((c.copies, c.assembler, c.inverser), (3, false, true));
        assert_eq!(c.pages, Pages::Plages(vec![(1, 2), (6, 6)]));
        assert_eq!(c.jeu, Jeu::Impaires);
        // Bureau n'a pas de recto verso : retiré.
        assert_eq!(c.recto_verso, RectoVerso::Recto);
        assert_eq!(
            (c.orientation, c.couleur, c.par_feuille, c.échelle),
            (Orientation::PaysageInversé, false, 4, 90.0)
        );
        // Sur Salon, le recto verso reste.
        let mut r = r;
        r.insert("printer".into(), valeur(Value::from("Salon")));
        let c = choix_de_départ(&r, &ps, &files, None, &Options::default()).unwrap();
        assert_eq!(
            (c.imprimante.as_str(), c.recto_verso),
            ("Salon", RectoVerso::BordLong)
        );
        // Passer à Bureau dans la boîte le retire.
        assert_eq!(adapter(c, &files[0]).recto_verso, RectoVerso::Recto);
    }

    #[test]
    fn départ_par_les_dimensions_et_pages_sans_sens() {
        let files = vec![file("Bureau", false)];
        // Un nom inconnu de la file, des dimensions d'A4 en paysage : l'A4
        // avec marges, pas sa variante sans marge.
        let r = s(&[
            ("paper-format", "custom_x"),
            ("paper-width", "297"),
            ("paper-height", "210"),
            ("print-pages", "current"),
        ]);
        let c = choix_de_départ(&r, &HashMap::new(), &files, None, &Options::default()).unwrap();
        assert_eq!(c.format.pwg, "iso_a4_210x297mm");
        // « current » sans has_current_page : toutes les pages.
        assert_eq!(c.pages, Pages::Toutes);
        let o = Options {
            page_actuelle: true,
            ..Options::default()
        };
        assert_eq!(
            choix_de_départ(&r, &HashMap::new(), &files, None, &o)
                .unwrap()
                .pages,
            Pages::Actuelle
        );
        // Valeurs hors de la file : bornées.
        let r = s(&[("n-copies", "500"), ("number-up", "3"), ("scale", "0")]);
        let c = choix_de_départ(&r, &HashMap::new(), &files, None, &Options::default()).unwrap();
        assert_eq!((c.copies, c.par_feuille, c.échelle), (99, 1, 1.0));
    }

    #[test]
    fn réglages_au_format_de_gtk() {
        let files = vec![file("Salon", true)];
        let mut c = choix_de_départ(
            &HashMap::new(),
            &HashMap::new(),
            &files,
            None,
            &Options::default(),
        )
        .unwrap();
        c.format = files[0].format("iso_a4").unwrap().clone();
        c.copies = 2;
        c.recto_verso = RectoVerso::BordCourt;
        c.orientation = Orientation::Paysage;
        c.pages = Pages::Plages(vec![(1, 3), (5, 5)]);
        let r = réglages(&c);
        for (k, v) in [
            ("printer", "Salon"),
            ("n-copies", "2"),
            ("collate", "true"),
            ("reverse", "false"),
            ("duplex", "horizontal"),
            ("orientation", "landscape"),
            ("paper-format", "iso_a4"),
            ("paper-width", "210"),
            ("paper-height", "297"),
            ("use-color", "true"),
            ("number-up", "1"),
            ("scale", "100"),
            ("page-set", "all"),
            ("print-pages", "ranges"),
            ("page-ranges", "0-2,4"),
        ] {
            assert_eq!(texte(&r, k), v, "{k}");
        }
        // Toutes les valeurs sont des chaînes.
        assert!(r.values().all(|v| matches!(&**v, Value::Str(_))));
        let m = mise_en_page(
            &c,
            Marges {
                haut: 2.96,
                bas: 3.0,
                gauche: 4.0,
                droite: 5.0,
            },
        );
        assert_eq!(texte(&m, "Name"), "iso_a4");
        assert_eq!(texte(&m, "DisplayName"), "A4");
        assert_eq!(texte(&m, "Orientation"), "landscape");
        assert_eq!(nombre(&m, "Width"), Some(210.0));
        assert_eq!(nombre(&m, "Height"), Some(297.0));
        assert_eq!(nombre(&m, "MarginTop"), Some(2.96));
        assert_eq!(nombre(&m, "MarginRight"), Some(5.0));
        assert!(matches!(m.get("Width").map(|v| &**v), Some(Value::F64(_))));
        // Variante sans marge : marges nulles.
        c.format = files[0].format("om_a4.fb_210x297mm").unwrap().clone();
        assert_eq!(
            nombre(&mise_en_page(&c, Marges::default()), "MarginLeft"),
            Some(0.0)
        );
        let res = résultats(&c, Marges::default(), 4);
        assert!(matches!(
            res.get("token").map(|v| &**v),
            Some(Value::U32(4))
        ));
        assert!(matches!(
            res.get("settings").map(|v| &**v),
            Some(Value::Dict(_))
        ));
        assert!(matches!(
            res.get("page-setup").map(|v| &**v),
            Some(Value::Dict(_))
        ));
        // Plus de plage : toutes les pages, sans page-ranges.
        c.pages = Pages::Sélection;
        let r = réglages(&c);
        assert_eq!(texte(&r, "print-pages"), "selection");
        assert!(!r.contains_key("page-ranges"));
    }

    #[test]
    fn options_de_lp() {
        let salon = file("Salon", true);
        let mut c = choix_de_départ(
            &HashMap::new(),
            &HashMap::new(),
            std::slice::from_ref(&salon),
            None,
            &Options::default(),
        )
        .unwrap();
        c.format = salon.format("iso_a4").unwrap().clone();
        let o = |c: &Choix, j: bool| -> Vec<String> {
            options_lp(c, &salon, j)
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect()
        };
        assert_eq!(
            o(&c, true),
            vec![
                "media=iso_a4_210x297mm",
                "sides=one-sided",
                "print-color-mode=color"
            ]
        );
        c.copies = 2;
        c.assembler = false;
        c.inverser = true;
        c.jeu = Jeu::Paires;
        c.par_feuille = 2;
        c.couleur = false;
        c.recto_verso = RectoVerso::BordLong;
        c.orientation = Orientation::Paysage;
        c.pages = Pages::Plages(vec![(2, 4)]);
        let avec = o(&c, true);
        assert_eq!(
            avec,
            vec![
                "media=iso_a4_210x297mm",
                "sides=two-sided-long-edge",
                "print-color-mode=monochrome",
                "collate=false",
                "outputorder=reverse",
                "page-set=even",
                "number-up=2"
            ]
        );
        // Sans jeton : CUPS applique aussi l'orientation et la plage.
        let sans = o(&c, false);
        assert_eq!(&sans[..avec.len()], &avec[..]);
        assert_eq!(
            &sans[avec.len()..],
            &["orientation-requested=4", "page-ranges=2-4"]
        );
        // Une file qui ne dit ni côtés ni couleur au choix : ni sides ni
        // print-color-mode.
        let mut nue = salon.clone();
        nue.côtés.clear();
        nue.couleur_au_choix = false;
        let o = options_lp(&c, &nue, true);
        assert!(
            !o.iter()
                .any(|(k, _)| k == "sides" || k == "print-color-mode")
        );
    }

    #[test]
    fn jetons_à_usage_unique() {
        let files = vec![file("Salon", true)];
        let c = choix_de_départ(
            &HashMap::new(),
            &HashMap::new(),
            &files,
            None,
            &Options::default(),
        )
        .unwrap();
        let mut j = Jetons::default();
        let t0 = Instant::now();
        let a = j.donner(c.clone(), t0);
        let b = j.donner(c.clone(), t0);
        assert!(a != 0 && b != 0 && a != b);
        assert_eq!(j.prendre(a, t0 + Duration::from_secs(60)), Some(c.clone()));
        assert_eq!(
            j.prendre(a, t0 + Duration::from_secs(61)),
            None,
            "déjà servi"
        );
        assert_eq!(j.prendre(b, t0 + DURÉE_DU_JETON), None, "expiré");
        assert_eq!(j.prendre(999, t0), None);
        // Les expirés sont oubliés au jeton suivant.
        let _ = j.donner(c.clone(), t0);
        let d = j.donner(c, t0 + DURÉE_DU_JETON + Duration::from_secs(1));
        assert_eq!(j.tenus.len(), 1);
        assert!(j.tenus.contains_key(&d));
        // Le compteur ne rend jamais 0.
        let mut k = Jetons {
            dernier: u32::MAX,
            tenus: HashMap::new(),
        };
        let c = choix_de_départ(
            &HashMap::new(),
            &HashMap::new(),
            &files,
            None,
            &Options::default(),
        )
        .unwrap();
        assert_eq!(k.donner(c, t0), 1);
    }
}
