//! CUPS (MLG-425) : la lecture des imprimantes et l'envoi des travaux, pour
//! toutes les surfaces de hyprdesk qui en parlent — la boîte d'impression du
//! portail (`portal_impression`), la ligne « Impression » de doctor, et la
//! page de Réglages « Imprimantes et scanners » (MLG-488, `crate::printers`).
//! Un seul module lit CUPS, dans le cœur.
//!
//! Sans crate : les outils de CUPS, en commande. `lpstat` pour l'ordonnanceur
//! et les files, `ipptool` pour les attributs IPP d'une file (formats en noms
//! PWG, recto verso, couleur, état) et d'un travail, `lp` pour l'envoi. Les
//! sorties sont lues en `LC_ALL=C` (lpstat est traduit). La boîte
//! d'impression ne modifie jamais une file ni le défaut de l'utilisateur ;
//! ces gestes (`lpadmin`, `lpoptions -d`) sont ceux de la page Imprimantes et
//! scanners, à la demande de l'utilisateur (`crate::printers`).
//!
//! Les fonctions de lecture (`lire_…`, `format_pwg`, `travail_de_lp`…) sont
//! pures et testées ; seules [`lire`], [`état_du_travail`] et [`envoyer`]
//! lancent des commandes.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Outils de CUPS appelés.
pub const LP: &str = "lp";
pub const LPSTAT: &str = "lpstat";
pub const IPPTOOL: &str = "ipptool";

/// Ce que CUPS permet, dans l'ordre où on le constate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum État {
    /// Un outil de CUPS manque (`lp`, `lpstat` ou `ipptool`) : CUPS n'est pas
    /// installé.
    Absent(&'static str),
    /// L'ordonnanceur ne répond pas (`cups.service` arrêté).
    Arrêté,
    /// CUPS tourne, aucune file n'est configurée.
    SansImprimante,
    /// Au moins une file.
    Prêt,
}

impl État {
    /// L'état dit en clair, pour la boîte et doctor.
    pub fn texte(&self) -> String {
        match self {
            État::Absent(outil) => crate::tr!(
                "L'impression passe par CUPS, qui n'est pas installé ({outil} absent).",
                outil = outil
            ),
            État::Arrêté => {
                crate::i18n::tr("Le service d'impression CUPS est arrêté.").to_string()
            }
            État::SansImprimante => {
                crate::i18n::tr("Aucune imprimante n'est configurée dans CUPS.").to_string()
            }
            État::Prêt => crate::i18n::tr("CUPS est prêt.").to_string(),
        }
    }
}

/// L'état de CUPS d'après les outils présents, l'ordonnanceur et les files.
pub fn état(présent: impl Fn(&str) -> bool, ordonnanceur: bool, files: &[String]) -> État {
    for outil in [LP, LPSTAT, IPPTOOL] {
        if !présent(outil) {
            return État::Absent(outil);
        }
    }
    if !ordonnanceur {
        État::Arrêté
    } else if files.is_empty() {
        État::SansImprimante
    } else {
        État::Prêt
    }
}

/// `lpstat -r` : l'ordonnanceur tourne-t-il ?
pub fn lire_ordonnanceur(sortie: &str) -> bool {
    sortie.lines().any(|l| l.trim() == "scheduler is running")
}

/// `lpstat -e` : les files, une par ligne.
pub fn lire_files(sortie: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for l in sortie.lines() {
        let n = l.trim();
        if !n.is_empty() && !n.contains(char::is_whitespace) && !v.iter().any(|x| x == n) {
            v.push(n.to_string());
        }
    }
    v
}

/// `lpstat -p` : les files installées (`printer NOM is idle. …`), sans les
/// imprimantes découvertes sur le réseau que CUPS sert sans installation.
pub fn lire_permanentes(sortie: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for l in sortie.lines() {
        if let Some(r) = l.strip_prefix("printer ")
            && let Some(n) = r.split_whitespace().next()
            && !v.iter().any(|x| x == n)
        {
            v.push(n.to_string());
        }
    }
    v
}

/// Un travail en attente (`lpstat -o`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Travail {
    /// L'identifiant de CUPS (`HP-Tango-12`), celui de `cancel`.
    pub id: String,
    pub file: String,
    pub propriétaire: String,
    pub octets: u64,
    /// La date telle que CUPS l'écrit.
    pub date: String,
}

/// `lpstat -o` (en `LC_ALL=C`) : `HP-Tango-12  jacques  1024  Mon Dec  1
/// 10:00:00 2026`. La file est l'identifiant sans son numéro final.
pub fn lire_travaux(sortie: &str) -> Vec<Travail> {
    sortie
        .lines()
        .filter_map(|l| {
            let mut m = l.split_whitespace();
            let id = m.next()?;
            let propriétaire = m.next()?.to_string();
            let octets = m.next()?.parse().ok()?;
            let date = m.collect::<Vec<_>>().join(" ");
            let (file, n) = id.rsplit_once('-')?;
            n.parse::<u32>().ok()?;
            Some(Travail {
                id: id.to_string(),
                file: file.to_string(),
                propriétaire,
                octets,
                date,
            })
        })
        .collect()
}

/// `lpstat -d` : la file par défaut (`system default destination: X`).
pub fn lire_défaut(sortie: &str) -> Option<String> {
    sortie.lines().find_map(|l| {
        let n = l.trim().strip_prefix("system default destination:")?.trim();
        (!n.is_empty()).then(|| n.to_string())
    })
}

/// Les attributs de la réponse d'un `ipptool -tv` : `nom (type) = valeur`,
/// lus après la ligne `RECEIVED:` (les attributs de la demande, affichés
/// avant, sont écartés). Valeur gardée telle quelle.
pub fn lire_attributs(sortie: &str) -> HashMap<String, (String, String)> {
    let mut v = HashMap::new();
    let mut réponse = false;
    for l in sortie.lines() {
        let t = l.trim();
        if t.starts_with("RECEIVED:") {
            réponse = true;
            continue;
        }
        if !réponse {
            continue;
        }
        let Some((gauche, valeur)) = t.split_once(" =") else {
            continue;
        };
        let Some((nom, genre)) = gauche.split_once(" (") else {
            continue;
        };
        let Some(genre) = genre.strip_suffix(')') else {
            continue;
        };
        if nom.is_empty() || nom.contains(' ') {
            continue;
        }
        v.entry(nom.to_string())
            .or_insert((genre.to_string(), valeur.trim().to_string()));
    }
    v
}

/// Les valeurs d'un attribut : séparées par des virgules pour un `1setOf`
/// de mots-clés ou de nombres, entière sinon (un texte peut porter une
/// virgule).
fn valeurs(attrs: &HashMap<String, (String, String)>, nom: &str) -> Vec<String> {
    match attrs.get(nom) {
        None => Vec::new(),
        Some((genre, v)) if genre == "no-value" || v == "no-value" => Vec::new(),
        Some((genre, v)) if genre.starts_with("1setOf") => v
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        Some((_, v)) if v.is_empty() => Vec::new(),
        Some((_, v)) => vec![v.clone()],
    }
}

fn valeur(attrs: &HashMap<String, (String, String)>, nom: &str) -> Option<String> {
    valeurs(attrs, nom).into_iter().next()
}

/// Un format de papier, d'après son nom PWG 5101.1 (`iso_a4_210x297mm`).
#[derive(Debug, Clone, PartialEq)]
pub struct Format {
    /// Le nom complet, tel que CUPS l'attend (`media=`).
    pub pwg: String,
    /// Le nom sans dimensions (`iso_a4`), celui de GTK (`paper-format`).
    pub nom: String,
    pub largeur_mm: f64,
    pub hauteur_mm: f64,
    /// Variante sans marge (`.fb`, « full bleed », chez HP).
    pub sans_marge: bool,
}

/// Lit un nom PWG : `classe_nom_LxHunité`, l'unité `mm` ou `in`. Les plages
/// (`custom_min_…`, `custom_max_…`) ne sont pas des formats.
pub fn format_pwg(pwg: &str) -> Option<Format> {
    let (tête, taille) = pwg.rsplit_once('_')?;
    if tête.starts_with("custom_") || !tête.contains('_') {
        return None;
    }
    let (dims, facteur) = match taille.strip_suffix("mm") {
        Some(d) => (d, 1.0),
        None => (taille.strip_suffix("in")?, 25.4),
    };
    let (l, h) = dims.split_once('x')?;
    let l: f64 = l.parse().ok()?;
    let h: f64 = h.parse().ok()?;
    if !(l > 0.0 && h > 0.0) {
        return None;
    }
    let arrondi = |x: f64| (x * facteur * 100.0).round() / 100.0;
    Some(Format {
        pwg: pwg.to_string(),
        nom: tête.to_string(),
        largeur_mm: arrondi(l),
        hauteur_mm: arrondi(h),
        sans_marge: tête.ends_with(".fb") || tête.contains(".fb."),
    })
}

/// Un nombre de millimètres lisible : sans décimale inutile, virgule
/// française (`104,9`).
pub fn mm(x: f64) -> String {
    let s = format!("{:.1}", (x * 10.0).round() / 10.0);
    let s = s.strip_suffix(".0").unwrap_or(&s).to_string();
    s.replace('.', ",")
}

impl Format {
    /// Le nom court (`A4`, `Letter`), sans les dimensions ; `None` pour un
    /// format sans nom courant.
    pub fn nom_court(&self) -> Option<String> {
        let (classe, nom) = self.nom.split_once('_')?;
        let nom = nom.trim_end_matches(".fb");
        let iso = |n: &str| {
            let mut c = n.chars();
            let lettre = c.next()?;
            let reste: String = c.collect();
            (matches!(lettre, 'a' | 'b' | 'c')
                && !reste.is_empty()
                && reste.bytes().all(|b| b.is_ascii_digit()))
            .then(|| format!("{}{reste}", lettre.to_ascii_uppercase()))
        };
        let court = match (classe, nom) {
            ("iso", "dl") => "DL".to_string(),
            ("iso", n) => iso(n)?,
            ("jis", n) => format!("{} JIS", iso(n)?),
            ("na", "letter") => "Letter".to_string(),
            ("na", "legal") => "Legal".to_string(),
            ("na", "executive") => "Executive".to_string(),
            ("na", "ledger") => "Ledger".to_string(),
            ("na", "govt-letter") => "Government Letter".to_string(),
            ("jpn", "hagaki") => "Hagaki".to_string(),
            _ => return None,
        };
        Some(court)
    }

    /// Le libellé de la boîte : « A4 (210 × 297 mm) », « 104,9 × 148,08 mm
    /// » pour un format sans nom courant ; « sans marge » pour une variante
    /// `.fb`.
    pub fn libellé(&self) -> String {
        let dims = format!("{} × {} mm", mm(self.largeur_mm), mm(self.hauteur_mm));
        let base = match self.nom_court() {
            Some(n) => format!("{n} ({dims})"),
            None => dims,
        };
        if self.sans_marge {
            crate::tr!("{format}, sans marge", format = base)
        } else {
            base
        }
    }
}

/// Les marges d'impression d'une file, en millimètres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marges {
    pub haut: f64,
    pub bas: f64,
    pub gauche: f64,
    pub droite: f64,
}

impl Default for Marges {
    /// Celles de GTK pour une imprimante qui ne dit rien : 6,35 mm.
    fn default() -> Self {
        Marges {
            haut: 6.35,
            bas: 6.35,
            gauche: 6.35,
            droite: 6.35,
        }
    }
}

/// Les marges d'une collection `media-col` (`media-top-margin=296`, en
/// centièmes de millimètre) ; celles par défaut pour une marge absente.
pub fn lire_marges(collection: &str) -> Marges {
    let lire = |clé: &str| -> Option<f64> {
        let i = collection.find(&format!("{clé}="))? + clé.len() + 1;
        let n: String = collection[i..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        n.parse::<f64>().ok().map(|x| x / 100.0)
    };
    let d = Marges::default();
    Marges {
        haut: lire("media-top-margin").unwrap_or(d.haut),
        bas: lire("media-bottom-margin").unwrap_or(d.bas),
        gauche: lire("media-left-margin").unwrap_or(d.gauche),
        droite: lire("media-right-margin").unwrap_or(d.droite),
    }
}

/// L'état d'une file (`printer-state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ÉtatFile {
    Repos,
    Occupée,
    Arrêtée,
}

/// Une file de CUPS, telle que la boîte la montre.
#[derive(Debug, Clone, PartialEq)]
pub struct Imprimante {
    /// Le nom de la file (`HP-Tango`), celui de `lp -d`.
    pub nom: String,
    /// Sa description (`printer-info`), sinon son nom.
    pub description: String,
    pub lieu: String,
    pub modèle: String,
    pub état: ÉtatFile,
    /// `printer-state-reasons`, sans `none`.
    pub raisons: Vec<String>,
    pub message: String,
    pub accepte: bool,
    /// Formats de la file, dans son ordre ; plages et noms illisibles
    /// écartés.
    pub formats: Vec<Format>,
    /// Le format par défaut (`media-default`, nom PWG complet).
    pub format_défaut: Option<String>,
    pub marges: Marges,
    /// `sides-supported` (`one-sided`, `two-sided-long-edge`…).
    pub côtés: Vec<String>,
    /// La file imprime en couleur et en niveaux de gris.
    pub couleur_au_choix: bool,
    /// La couleur par défaut (`print-color-mode-default` ≠ `monochrome`).
    pub couleur_défaut: bool,
    pub copies_max: u32,
    /// `number-up-supported` (1 au moins).
    pub par_feuille: Vec<u32>,
    /// Les consommables (`marker-names`, `marker-levels`, `marker-colors`) :
    /// Réglages → Imprimantes et scanners (MLG-488).
    pub encres: Vec<Encre>,
    /// L'adresse de l'appareil (`device-uri`), vide si CUPS ne la dit pas.
    pub adresse: String,
}

/// Un consommable d'une imprimante (cartouche, toner).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encre {
    pub nom: String,
    /// Le niveau en %, `None` s'il est inconnu (niveaux négatifs d'IPP).
    pub niveau: Option<u8>,
    /// La couleur (`#RRGGBB`, la première d'un consommable à plusieurs
    /// couleurs), `None` sans.
    pub couleur: Option<String>,
}

/// Les consommables lus dans les attributs `marker-*`, dans leur ordre.
pub fn lire_encres(attrs: &HashMap<String, (String, String)>) -> Vec<Encre> {
    let noms = valeurs(attrs, "marker-names");
    let niveaux = valeurs(attrs, "marker-levels");
    let couleurs = valeurs(attrs, "marker-colors");
    noms.iter()
        .enumerate()
        .map(|(i, n)| Encre {
            nom: n.clone(),
            niveau: niveaux
                .get(i)
                .and_then(|v| v.parse::<i32>().ok())
                .filter(|v| *v >= 0)
                .map(|v| v.min(100) as u8),
            couleur: couleurs.get(i).and_then(|c| {
                let c = c.trim();
                (c.starts_with('#')
                    && c.len() >= 7
                    && c[1..7].chars().all(|x| x.is_ascii_hexdigit()))
                .then(|| c[..7].to_string())
            }),
        })
        .collect()
}

impl Imprimante {
    /// La file sait imprimer recto verso.
    pub fn recto_verso(&self) -> bool {
        self.côtés.iter().any(|c| c.starts_with("two-sided"))
    }

    /// Le format nommé `pwg` (nom complet ou nom GTK sans dimensions).
    pub fn format(&self, pwg: &str) -> Option<&Format> {
        self.formats
            .iter()
            .find(|f| f.pwg == pwg)
            .or_else(|| self.formats.iter().find(|f| f.nom == pwg))
    }
}

/// Une file d'après la réponse de Get-Printer-Attributes ([`TEST_FILE`]).
pub fn lire_imprimante(nom: &str, attrs: &HashMap<String, (String, String)>) -> Imprimante {
    let état = match valeur(attrs, "printer-state").as_deref() {
        Some("processing") | Some("4") => ÉtatFile::Occupée,
        Some("stopped") | Some("5") => ÉtatFile::Arrêtée,
        _ => ÉtatFile::Repos,
    };
    let raisons: Vec<String> = valeurs(attrs, "printer-state-reasons")
        .into_iter()
        .filter(|r| r != "none")
        .collect();
    let couleurs = valeurs(attrs, "print-color-mode-supported");
    let couleur_au_choix = couleurs.iter().any(|c| c == "monochrome")
        && couleurs.iter().any(|c| c == "color" || c == "auto");
    let couleur_défaut = valeur(attrs, "print-color-mode-default")
        .map(|c| c != "monochrome" && c != "process-monochrome")
        .unwrap_or(couleur_au_choix);
    let copies_max = valeur(attrs, "copies-supported")
        .and_then(|r| r.rsplit('-').next().and_then(|n| n.trim().parse().ok()))
        .unwrap_or(1u32)
        .max(1);
    let mut par_feuille: Vec<u32> = valeurs(attrs, "number-up-supported")
        .iter()
        .filter_map(|n| n.parse().ok())
        .filter(|n| *n >= 1)
        .collect();
    if !par_feuille.contains(&1) {
        par_feuille.insert(0, 1);
    }
    let mut formats: Vec<Format> = Vec::new();
    for f in valeurs(attrs, "media-supported")
        .iter()
        .filter_map(|m| format_pwg(m))
    {
        if !formats.iter().any(|x| x.pwg == f.pwg) {
            formats.push(f);
        }
    }
    let description = valeur(attrs, "printer-info").unwrap_or_else(|| nom.to_string());
    Imprimante {
        nom: nom.to_string(),
        description,
        lieu: valeur(attrs, "printer-location").unwrap_or_default(),
        modèle: valeur(attrs, "printer-make-and-model").unwrap_or_default(),
        état,
        raisons,
        message: valeur(attrs, "printer-state-message").unwrap_or_default(),
        accepte: valeur(attrs, "printer-is-accepting-jobs").is_none_or(|v| v == "true"),
        formats,
        format_défaut: valeur(attrs, "media-default"),
        marges: valeur(attrs, "media-col-default")
            .map(|c| lire_marges(&c))
            .unwrap_or_default(),
        côtés: valeurs(attrs, "sides-supported"),
        couleur_au_choix,
        couleur_défaut,
        copies_max,
        par_feuille,
        encres: lire_encres(attrs),
        adresse: valeur(attrs, "device-uri").unwrap_or_default(),
    }
}

/// Une raison d'état de CUPS en clair (`media-empty-error` → « plus de
/// papier »), sans son suffixe de gravité ; `None` pour une raison sans
/// intérêt pour l'utilisateur.
pub fn raison_en_clair(raison: &str) -> Option<String> {
    let r = raison
        .trim_end_matches("-error")
        .trim_end_matches("-warning")
        .trim_end_matches("-report");
    let t = match r {
        "none" => return None,
        "media-empty" | "media-needed" => crate::i18n::tr("plus de papier"),
        "media-jam" => crate::i18n::tr("papier coincé"),
        "toner-empty" | "marker-supply-empty" => crate::i18n::tr("plus d'encre"),
        "toner-low" | "marker-supply-low" => crate::i18n::tr("encre bientôt épuisée"),
        "door-open" | "cover-open" | "interlock-open" => crate::i18n::tr("capot ouvert"),
        "offline" | "shutdown" => crate::i18n::tr("hors ligne"),
        "paused" => crate::i18n::tr("suspendue"),
        "connecting-to-device" => crate::i18n::tr("connexion à l'imprimante"),
        "timed-out" => crate::i18n::tr("l'imprimante ne répond pas"),
        "output-area-full" => crate::i18n::tr("bac de sortie plein"),
        r if r.starts_with("cups-") => return None,
        _ => return Some(raison.to_string()),
    };
    Some(t.to_string())
}

impl Imprimante {
    /// L'état dit en clair : « Prête », « Occupée », « Arrêtée : plus de
    /// papier », « Refuse les travaux ».
    pub fn état_en_clair(&self) -> String {
        let raisons: Vec<String> = self
            .raisons
            .iter()
            .filter_map(|r| raison_en_clair(r))
            .collect();
        let base = if !self.accepte {
            crate::i18n::tr("Refuse les travaux")
        } else {
            match self.état {
                ÉtatFile::Repos => crate::i18n::tr("Prête"),
                ÉtatFile::Occupée => crate::i18n::tr("Occupée"),
                ÉtatFile::Arrêtée => crate::i18n::tr("Arrêtée"),
            }
        };
        if raisons.is_empty() {
            base.to_string()
        } else {
            crate::tr!(
                "{état} : {raisons}",
                état = base,
                raisons = raisons.join(", ")
            )
        }
    }
}

/// L'état d'un travail (`job-state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ÉtatTravail {
    EnAttente,
    Retenu,
    EnCours,
    Arrêté,
    Annulé,
    Abandonné,
    Terminé,
}

impl ÉtatTravail {
    /// D'après le mot-clé (ou le nombre) de `job-state`.
    pub fn de(v: &str) -> Option<Self> {
        Some(match v {
            "pending" | "3" => ÉtatTravail::EnAttente,
            "pending-held" | "4" => ÉtatTravail::Retenu,
            "processing" | "5" => ÉtatTravail::EnCours,
            "processing-stopped" | "6" => ÉtatTravail::Arrêté,
            "canceled" | "7" => ÉtatTravail::Annulé,
            "aborted" | "8" => ÉtatTravail::Abandonné,
            "completed" | "9" => ÉtatTravail::Terminé,
            _ => return None,
        })
    }

    /// Le travail est fini (bien ou mal) : plus rien à suivre.
    pub fn fini(self) -> bool {
        matches!(
            self,
            ÉtatTravail::Annulé | ÉtatTravail::Abandonné | ÉtatTravail::Terminé
        )
    }
}

/// L'état d'un travail lu dans la réponse de Get-Job-Attributes
/// ([`TEST_TRAVAIL`]) : état, raisons utiles en clair, message de la file.
pub fn lire_travail(
    attrs: &HashMap<String, (String, String)>,
) -> Option<(ÉtatTravail, Vec<String>, String)> {
    let état = ÉtatTravail::de(&valeur(attrs, "job-state")?)?;
    let raisons = valeurs(attrs, "job-state-reasons")
        .iter()
        .filter(|r| {
            !matches!(
                r.as_str(),
                "job-incoming"
                    | "job-queued"
                    | "job-printing"
                    | "job-completed-successfully"
                    | "processing-to-stop-point"
                    | "job-data-insufficient"
            )
        })
        .filter_map(|r| raison_en_clair(r))
        .collect();
    let message = valeur(attrs, "job-printer-state-message").unwrap_or_default();
    Some((état, raisons, message))
}

/// La réponse de `lp` : `request id is HP-Tango-12 (1 file(s))` → la file
/// et le numéro du travail.
pub fn travail_de_lp(sortie: &str) -> Option<(String, u32)> {
    sortie.lines().find_map(|l| {
        let suite = l.trim().strip_prefix("request id is ")?;
        let id = suite.split_whitespace().next()?;
        let (file, n) = id.rsplit_once('-')?;
        Some((file.to_string(), n.parse().ok()?))
    })
}

/// Les arguments de `lp` : la file, le titre, les copies, les options
/// (`-o clé=valeur`), puis le fichier après `--`.
pub fn arguments_lp(
    file: &str,
    titre: &str,
    copies: u32,
    options: &[(String, String)],
    fichier: &Path,
) -> Vec<String> {
    let mut a = vec!["-d".to_string(), file.to_string()];
    let titre = titre.trim();
    if !titre.is_empty() {
        a.push("-t".to_string());
        a.push(titre.to_string());
    }
    if copies > 1 {
        a.push("-n".to_string());
        a.push(copies.to_string());
    }
    for (k, v) in options {
        a.push("-o".to_string());
        a.push(format!("{k}={v}"));
    }
    a.push("--".to_string());
    a.push(fichier.display().to_string());
    a
}

/// Fichier de test d'`ipptool` : les attributs d'une file que la boîte lit.
pub const TEST_FILE: &str = r#"{
  NAME "hyprdesk : attributs d'une file"
  OPERATION Get-Printer-Attributes
  GROUP operation-attributes-tag
  ATTR charset attributes-charset utf-8
  ATTR naturalLanguage attributes-natural-language en
  ATTR uri printer-uri $uri
  ATTR keyword requested-attributes printer-name,printer-info,printer-location,printer-make-and-model,printer-state,printer-state-reasons,printer-state-message,printer-is-accepting-jobs,media-supported,media-default,media-col-default,sides-supported,sides-default,print-color-mode-supported,print-color-mode-default,copies-supported,number-up-supported,orientation-requested-supported,page-ranges-supported,marker-names,marker-levels,marker-colors,device-uri
  STATUS successful-ok
}
"#;

/// Fichier de test d'`ipptool` : l'état d'un travail.
pub const TEST_TRAVAIL: &str = r#"{
  NAME "hyprdesk : état d'un travail"
  OPERATION Get-Job-Attributes
  GROUP operation-attributes-tag
  ATTR charset attributes-charset utf-8
  ATTR naturalLanguage attributes-natural-language en
  ATTR uri printer-uri $uri
  ATTR integer job-id $jobid
  ATTR keyword requested-attributes job-state,job-state-reasons,job-printer-state-message
  STATUS successful-ok
}
"#;

/// L'hôte de CUPS pour les adresses IPP : `CUPS_SERVER` s'il nomme un hôte
/// (pas une socket), sinon `localhost`.
pub fn hôte(cups_server: Option<&str>) -> String {
    match cups_server.map(str::trim) {
        Some(s) if !s.is_empty() && !s.starts_with('/') => s.to_string(),
        _ => "localhost".to_string(),
    }
}

/// L'adresse IPP d'une file.
pub fn uri_de(hôte: &str, file: &str) -> String {
    format!("ipp://{hôte}/printers/{file}")
}

// --- Commandes -----------------------------------------------------------------

/// Lance `prog` en `LC_ALL=C` et rend sa sortie standard, ou une erreur
/// (outil absent, code non nul, plus de `délai`).
fn sortie(prog: &str, args: &[&str], délai: Duration) -> Result<String, String> {
    use std::io::Read;
    let mut child = std::process::Command::new(prog)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("{prog} : {e}"))?;
    let fin = Instant::now() + délai;
    let statut = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < fin => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{prog} : pas de réponse en {} s", délai.as_secs()));
            }
            Err(e) => return Err(format!("{prog} : {e}")),
        }
    };
    let mut out = String::new();
    let mut err = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err);
    }
    if statut.success() {
        Ok(out)
    } else {
        let msg = err
            .lines()
            .chain(out.lines())
            .find(|l| !l.trim().is_empty());
        Err(format!("{prog} : {}", msg.unwrap_or("échec").trim()))
    }
}

/// Le fichier de test `nom` écrit dans le dossier d'exécution de hyprdesk
/// (ipptool ne lit pas son test sur l'entrée standard).
fn fichier_de_test(nom: &str, texte: &str) -> Result<std::path::PathBuf, String> {
    let dossier = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("hyprdesk")
        .join("cups");
    std::fs::create_dir_all(&dossier).map_err(|e| format!("{} : {e}", dossier.display()))?;
    let p = dossier.join(nom);
    if std::fs::read_to_string(&p).ok().as_deref() != Some(texte) {
        std::fs::write(&p, texte).map_err(|e| format!("{} : {e}", p.display()))?;
    }
    Ok(p)
}

const DÉLAI: Duration = Duration::from_secs(5);

/// Ce que CUPS dit, d'un coup : son état, ses files et la file par défaut.
#[derive(Debug, Clone, PartialEq)]
pub struct Cups {
    pub état: État,
    pub imprimantes: Vec<Imprimante>,
    pub défaut: Option<String>,
}

/// L'état de CUPS et ses files, sans lire leurs attributs (doctor) : outils,
/// ordonnanceur (`lpstat -r`), files (`lpstat -e`).
pub fn lire_état() -> (État, Vec<String>) {
    let présent = crate::launch::executable;
    if let é @ État::Absent(_) = état(présent, true, &["x".to_string()]) {
        return (é, Vec::new());
    }
    let actif = sortie(LPSTAT, &["-r"], DÉLAI)
        .map(|s| lire_ordonnanceur(&s))
        .unwrap_or(false);
    if !actif {
        return (État::Arrêté, Vec::new());
    }
    let files = sortie(LPSTAT, &["-e"], DÉLAI)
        .map(|s| lire_files(&s))
        .unwrap_or_default();
    (état(présent, true, &files), files)
}

/// L'état de CUPS en une précision de la ligne « Impression » de doctor :
/// prêt, avec ses files ; sinon ce qui manque, comme la boîte le dit.
pub fn résumé(é: &État, files: &[String]) -> String {
    match é {
        État::Prêt => crate::tr!(
            "CUPS prêt : {n} imprimante(s) ({files})",
            n = files.len(),
            files = files.join(", ")
        ),
        _ => é.texte(),
    }
}

/// Lit CUPS : outils, ordonnanceur, files et leurs attributs. Une file dont
/// les attributs ne se lisent pas est gardée sous son nom seul (la boîte la
/// montre, `lp` dira l'erreur).
pub fn lire() -> Cups {
    let (é, files) = lire_état();
    if é != État::Prêt {
        return Cups {
            état: é,
            imprimantes: Vec::new(),
            défaut: None,
        };
    }
    let défaut = sortie(LPSTAT, &["-d"], DÉLAI)
        .ok()
        .and_then(|s| lire_défaut(&s));
    let hôte = hôte(std::env::var("CUPS_SERVER").ok().as_deref());
    let test = fichier_de_test("file.test", TEST_FILE);
    let imprimantes = files
        .iter()
        .map(|f| {
            let attrs = test
                .as_ref()
                .ok()
                .and_then(|t| {
                    let uri = uri_de(&hôte, f);
                    let t = t.display().to_string();
                    sortie(IPPTOOL, &["-T", "5", "-tv", &uri, &t], DÉLAI)
                        .map_err(|e| tracing::warn!("cups : {f} : {e}"))
                        .ok()
                })
                .map(|s| lire_attributs(&s))
                .unwrap_or_default();
            lire_imprimante(f, &attrs)
        })
        .collect();
    Cups {
        état: État::Prêt,
        imprimantes,
        défaut,
    }
}

/// Les files installées (`lpstat -p`).
pub fn permanentes() -> Vec<String> {
    sortie(LPSTAT, &["-p"], DÉLAI)
        .map(|s| lire_permanentes(&s))
        .unwrap_or_default()
}

/// Les travaux en attente de toutes les files (`lpstat -o`).
pub fn travaux() -> Vec<Travail> {
    sortie(LPSTAT, &["-o"], DÉLAI)
        .map(|s| lire_travaux(&s))
        .unwrap_or_default()
}

/// Lance un outil de CUPS en `LC_ALL=C` et rend sa sortie (gestes de
/// l'utilisateur : `lp`, `cancel`, `lpoptions`).
pub fn commande(prog: &str, args: &[&str]) -> Result<String, String> {
    sortie(prog, args, Duration::from_secs(15))
}

/// L'état du travail `n` de la file `file`.
pub fn état_du_travail(file: &str, n: u32) -> Result<(ÉtatTravail, Vec<String>, String), String> {
    let test = fichier_de_test("travail.test", TEST_TRAVAIL)?;
    let uri = uri_de(&hôte(std::env::var("CUPS_SERVER").ok().as_deref()), file);
    let t = test.display().to_string();
    let n = n.to_string();
    let s = sortie(
        IPPTOOL,
        &["-T", "5", "-tv", "-d", &format!("jobid={n}"), &uri, &t],
        DÉLAI,
    )?;
    lire_travail(&lire_attributs(&s)).ok_or_else(|| "ipptool : état illisible".to_string())
}

/// Envoie `fichier` à la file : rend la file et le numéro du travail que
/// CUPS a pris.
pub fn envoyer(
    file: &str,
    titre: &str,
    copies: u32,
    options: &[(String, String)],
    fichier: &Path,
) -> Result<(String, u32), String> {
    let args = arguments_lp(file, titre, copies, options, fichier);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let s = sortie(LP, &args, Duration::from_secs(30))?;
    travail_de_lp(&s).ok_or_else(|| format!("lp : réponse illisible : {}", s.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encres_files_et_travaux() {
        let mut a = HashMap::new();
        a.insert(
            "marker-names".to_string(),
            (
                "1setOf nameWithoutLanguage".to_string(),
                "Black Cartridge,Tri-color Cartridge,Waste".to_string(),
            ),
        );
        a.insert(
            "marker-levels".to_string(),
            ("1setOf integer".to_string(), "60,-1,140".to_string()),
        );
        a.insert(
            "marker-colors".to_string(),
            (
                "1setOf nameWithoutLanguage".to_string(),
                "#000000,#00FFFF#FF00FF#FFFF00,none".to_string(),
            ),
        );
        let e = lire_encres(&a);
        assert_eq!(e.len(), 3);
        assert_eq!(
            (e[0].niveau, e[0].couleur.as_deref()),
            (Some(60), Some("#000000"))
        );
        assert_eq!(
            (e[1].niveau, e[1].couleur.as_deref()),
            (None, Some("#00FFFF"))
        );
        assert_eq!((e[2].niveau, e[2].couleur.as_deref()), (Some(100), None));
        assert!(lire_encres(&HashMap::new()).is_empty());
        assert_eq!(
            lire_permanentes(
                "printer HP-Tango is idle.  enabled since Sun\nprinter Salon disabled since x -\n\treason\n"
            ),
            ["HP-Tango", "Salon"]
        );
        let t = lire_travaux(
            "HP-Tango-12             jacques           1024   Mon 01 Dec 2026 10:00:00 AM CET\nbad line\n",
        );
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].file.as_str(), t[0].octets), ("HP-Tango", 1024));
        assert_eq!(t[0].id, "HP-Tango-12");
    }

    /// Sortie réelle d'`ipptool -tv` pour la file du poste (relevé
    /// 2026-11-29, formats raccourcis).
    const TANGO: &str = r#""/run/user/1000/hyprdesk/cups/file.test":
    Get-Printer-Attributes:
        attributes-charset (charset) = utf-8
        attributes-natural-language (naturalLanguage) = en
        printer-uri (uri) = ipp://localhost:631/printers/HP-Tango
        requested-attributes (1setOf keyword) = printer-name,printer-info
    hyprdesk : attributs d'une file                                      [PASS]
        RECEIVED: 1880 bytes in response
        status-code = successful-ok (successful-ok)
        attributes-charset (charset) = utf-8
        attributes-natural-language (naturalLanguage) = en
        printer-is-accepting-jobs (boolean) = true
        printer-state (enum) = idle
        printer-state-message (textWithoutLanguage) =
        printer-state-reasons (keyword) = none
        printer-name (nameWithoutLanguage) = HP-Tango
        printer-location (textWithoutLanguage) =
        printer-info (textWithoutLanguage) = HP Tango, bureau
        orientation-requested-default (no-value) = no-value
        print-color-mode-default (keyword) = color
        copies-supported (rangeOfInteger) = 1-9999
        printer-make-and-model (textWithoutLanguage) = HP Tango, hpcups 3.24.4
        media-default (keyword) = na_letter_8.5x11in
        media-col-default (collection) = {media-size={x-dimension=21590 y-dimension=27940} media-bottom-margin=296 media-left-margin=296 media-right-margin=296 media-top-margin=296 media-type=stationery media-source=top}
        media-supported (1setOf keyword) = na_index-3x5_3x5in,iso_a6_105x148mm,om_a-6.fb_104.9x148.08mm,iso_a4_210x297mm,om_a4.fb_210x297mm,na_letter_8.5x11in,custom_min_3x5in,custom_max_8.5x14in,iso_a4_210x297mm
        print-color-mode-supported (1setOf keyword) = monochrome,color
        sides-supported (keyword) = one-sided
        sides-default (keyword) = one-sided
        number-up-supported (1setOf integer) = 1,2,4,6,9,16
        orientation-requested-supported (1setOf enum) = portrait,landscape,reverse-landscape,reverse-portrait
        page-ranges-supported (boolean) = true
"#;

    #[test]
    fn lpstat_lu() {
        assert!(lire_ordonnanceur("scheduler is running\n"));
        assert!(!lire_ordonnanceur("scheduler is not running\n"));
        assert!(!lire_ordonnanceur(""));
        assert_eq!(
            lire_files("HP-Tango\nPDF\n\nHP-Tango\n"),
            vec!["HP-Tango".to_string(), "PDF".to_string()]
        );
        assert_eq!(
            lire_défaut("system default destination: HP-Tango\n").as_deref(),
            Some("HP-Tango")
        );
        assert_eq!(lire_défaut("no system default destination\n"), None);
    }

    #[test]
    fn état_de_cups() {
        let tout = |_: &str| true;
        let files = vec!["HP-Tango".to_string()];
        assert_eq!(état(tout, true, &files), État::Prêt);
        assert_eq!(état(tout, true, &[]), État::SansImprimante);
        assert_eq!(état(tout, false, &files), État::Arrêté);
        assert_eq!(état(|p| p != IPPTOOL, true, &files), État::Absent(IPPTOOL));
        assert_eq!(état(|_| false, false, &[]), État::Absent(LP));
        assert!(État::Absent(LP).texte().contains("lp absent"));
        // La précision de doctor : les files quand CUPS est prêt, sinon ce
        // que la boîte dit.
        let r = résumé(&État::Prêt, &["HP-Tango".into(), "Bureau".into()]);
        assert!(r.contains('2') && r.contains("HP-Tango, Bureau"), "{r}");
        assert_eq!(résumé(&État::Arrêté, &[]), État::Arrêté.texte());
        assert!(résumé(&État::Absent(IPPTOOL), &[]).contains("ipptool absent"));
    }

    #[test]
    fn attributs_de_la_réponse_seule() {
        let a = lire_attributs(TANGO);
        // La demande (avant RECEIVED) n'est pas lue : pas de printer-uri.
        assert!(!a.contains_key("printer-uri"));
        assert!(!a.contains_key("requested-attributes"));
        assert!(!a.contains_key("status-code"));
        assert_eq!(a["printer-state"].1, "idle");
        assert_eq!(a["printer-state-message"].1, "");
        // Un texte garde ses virgules.
        assert_eq!(valeurs(&a, "printer-info"), vec!["HP Tango, bureau"]);
        assert_eq!(
            valeurs(&a, "orientation-requested-default"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn formats_pwg() {
        let a4 = format_pwg("iso_a4_210x297mm").unwrap();
        assert_eq!(
            (a4.nom.as_str(), a4.largeur_mm, a4.hauteur_mm),
            ("iso_a4", 210.0, 297.0)
        );
        assert!(!a4.sans_marge);
        assert_eq!(a4.libellé(), "A4 (210 × 297 mm)");
        let letter = format_pwg("na_letter_8.5x11in").unwrap();
        assert_eq!((letter.largeur_mm, letter.hauteur_mm), (215.9, 279.4));
        assert_eq!(letter.libellé(), "Letter (215,9 × 279,4 mm)");
        let fb = format_pwg("om_a-6.fb_104.9x148.08mm").unwrap();
        assert!(fb.sans_marge);
        assert_eq!(fb.nom_court(), None);
        assert_eq!(fb.libellé(), "104,9 × 148,1 mm, sans marge");
        assert_eq!(
            format_pwg("iso_a4.fb_210x297mm")
                .unwrap()
                .nom_court()
                .as_deref(),
            Some("A4")
        );
        assert_eq!(
            format_pwg("jis_b5_182x257mm")
                .unwrap()
                .nom_court()
                .as_deref(),
            Some("B5 JIS")
        );
        assert_eq!(
            format_pwg("iso_dl_110x220mm")
                .unwrap()
                .nom_court()
                .as_deref(),
            Some("DL")
        );
        for faux in [
            "custom_min_3x5in",
            "custom_max_8.5x14in",
            "a4",
            "iso_a4",
            "iso_a4_210x297",
            "iso_a4_0x297mm",
            "x_210x297mm",
        ] {
            assert_eq!(format_pwg(faux), None, "{faux}");
        }
    }

    #[test]
    fn marges_en_mm() {
        let m = lire_marges(
            "{media-size={x-dimension=21590 y-dimension=27940} media-bottom-margin=296 media-left-margin=0 media-right-margin=296 media-top-margin=500}",
        );
        assert_eq!((m.haut, m.bas, m.gauche, m.droite), (5.0, 2.96, 0.0, 2.96));
        assert_eq!(lire_marges("{}"), Marges::default());
    }

    #[test]
    fn la_file_du_poste() {
        let p = lire_imprimante("HP-Tango", &lire_attributs(TANGO));
        assert_eq!(p.description, "HP Tango, bureau");
        assert_eq!(p.modèle, "HP Tango, hpcups 3.24.4");
        assert_eq!(p.état, ÉtatFile::Repos);
        assert!(p.raisons.is_empty() && p.accepte);
        assert!(!p.recto_verso());
        assert!(p.couleur_au_choix && p.couleur_défaut);
        assert_eq!(p.copies_max, 9999);
        assert_eq!(p.par_feuille, vec![1, 2, 4, 6, 9, 16]);
        assert_eq!(p.format_défaut.as_deref(), Some("na_letter_8.5x11in"));
        // Plages écartées, doublon écarté.
        let noms: Vec<&str> = p.formats.iter().map(|f| f.pwg.as_str()).collect();
        assert_eq!(
            noms,
            vec![
                "na_index-3x5_3x5in",
                "iso_a6_105x148mm",
                "om_a-6.fb_104.9x148.08mm",
                "iso_a4_210x297mm",
                "om_a4.fb_210x297mm",
                "na_letter_8.5x11in"
            ]
        );
        assert_eq!(
            p.format("iso_a4").map(|f| f.pwg.as_str()),
            Some("iso_a4_210x297mm")
        );
        assert_eq!(p.marges.haut, 2.96);
        assert_eq!(p.état_en_clair(), "Prête");
    }

    #[test]
    fn une_file_arrêtée_dit_pourquoi() {
        let mut a = lire_attributs(TANGO);
        a.insert("printer-state".into(), ("enum".into(), "stopped".into()));
        a.insert(
            "printer-state-reasons".into(),
            (
                "1setOf keyword".into(),
                "media-empty-error,cups-waiting-for-job-completed,toner-low-warning".into(),
            ),
        );
        a.insert(
            "sides-supported".into(),
            (
                "1setOf keyword".into(),
                "one-sided,two-sided-long-edge,two-sided-short-edge".into(),
            ),
        );
        a.insert(
            "print-color-mode-supported".into(),
            ("keyword".into(), "monochrome".into()),
        );
        a.insert(
            "print-color-mode-default".into(),
            ("keyword".into(), "monochrome".into()),
        );
        let p = lire_imprimante("HP-Tango", &a);
        assert_eq!(
            p.état_en_clair(),
            "Arrêtée : plus de papier, encre bientôt épuisée"
        );
        assert!(p.recto_verso());
        assert!(!p.couleur_au_choix && !p.couleur_défaut);
        a.insert(
            "printer-is-accepting-jobs".into(),
            ("boolean".into(), "false".into()),
        );
        assert!(
            lire_imprimante("HP-Tango", &a)
                .état_en_clair()
                .starts_with("Refuse les travaux")
        );
        // Une file sans attributs lisibles : son nom, au repos, un seul
        // exemplaire par feuille.
        let vide = lire_imprimante("PDF", &HashMap::new());
        assert_eq!((vide.description.as_str(), vide.copies_max), ("PDF", 1));
        assert_eq!(vide.par_feuille, vec![1]);
        assert!(vide.accepte && vide.formats.is_empty());
    }

    #[test]
    fn travaux() {
        assert_eq!(
            travail_de_lp("request id is HP-Tango-12 (1 file(s))\n"),
            Some(("HP-Tango".to_string(), 12))
        );
        assert_eq!(
            travail_de_lp("request id is essai-de-file-3 (1 file(s))"),
            Some(("essai-de-file".to_string(), 3))
        );
        assert_eq!(
            travail_de_lp("lp: Error - The printer or class does not exist."),
            None
        );
        let réponse = "\n        RECEIVED: 300 bytes in response\n        job-state (enum) = processing-stopped\n        job-state-reasons (1setOf keyword) = job-printing,media-jam-error\n        job-printer-state-message (textWithoutLanguage) = Paper jam\n";
        let (é, raisons, msg) = lire_travail(&lire_attributs(réponse)).unwrap();
        assert_eq!(é, ÉtatTravail::Arrêté);
        assert!(!é.fini());
        assert_eq!(raisons, vec!["papier coincé".to_string()]);
        assert_eq!(msg, "Paper jam");
        let fini = "RECEIVED: 1\n job-state (enum) = completed\n job-state-reasons (keyword) = job-completed-successfully\n";
        let (é, raisons, _) = lire_travail(&lire_attributs(fini)).unwrap();
        assert!(é.fini() && é == ÉtatTravail::Terminé && raisons.is_empty());
        assert_eq!(lire_travail(&lire_attributs("RECEIVED: 1\n")), None);
    }

    #[test]
    fn arguments_de_lp() {
        let a = arguments_lp(
            "HP-Tango",
            " Facture ",
            2,
            &[
                ("sides".into(), "two-sided-long-edge".into()),
                ("media".into(), "iso_a4_210x297mm".into()),
            ],
            Path::new("/run/user/1000/hyprdesk/impression/1.pdf"),
        );
        assert_eq!(
            a,
            vec![
                "-d",
                "HP-Tango",
                "-t",
                "Facture",
                "-n",
                "2",
                "-o",
                "sides=two-sided-long-edge",
                "-o",
                "media=iso_a4_210x297mm",
                "--",
                "/run/user/1000/hyprdesk/impression/1.pdf"
            ]
        );
        // Un exemplaire, sans titre : ni -n ni -t ; le fichier après `--`
        // (un nom qui commence par un tiret n'est pas une option).
        let a = arguments_lp("P", "", 1, &[], Path::new("-x.pdf"));
        assert_eq!(a, vec!["-d", "P", "--", "-x.pdf"]);
    }

    #[test]
    fn adresses() {
        assert_eq!(hôte(None), "localhost");
        assert_eq!(hôte(Some("/run/cups/cups.sock")), "localhost");
        assert_eq!(hôte(Some("serveur:631")), "serveur:631");
        assert_eq!(
            uri_de("localhost", "HP-Tango"),
            "ipp://localhost/printers/HP-Tango"
        );
    }

    #[test]
    fn millimètres_lisibles() {
        assert_eq!(mm(210.0), "210");
        assert_eq!(mm(215.9), "215,9");
        assert_eq!(mm(148.08), "148,1");
    }
}
