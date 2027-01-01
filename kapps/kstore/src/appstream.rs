//! Lecture des métadonnées AppStream (collections XML du système, fichiers
//! metainfo installés) et des Desktop Entries (STORE.4).
//!
//! Entrées non fiables (§9.4) : taille du fichier, décompression, profondeur
//! XML, nombre de composants, longueur des textes et nombre de captures
//! sont bornés ; une déclaration `<!DOCTYPE>` est refusée (pas d'entités
//! externes ni internes) et seules les entités prédéfinies et les références
//! de caractère sont lues. La description est rendue en texte assaini
//! (paragraphes et puces), jamais en HTML.

use std::io::Read;
use std::path::{Path, PathBuf};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::modele::Capture;

/// Bornes de lecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limites {
    /// Fichier lu sur le disque (compressé ou non).
    pub fichier_max: u64,
    /// XML après décompression.
    pub decompresse_max: u64,
    pub profondeur_max: usize,
    pub composants_max: usize,
    /// Longueur d'un texte (nom, résumé, description).
    pub texte_max: usize,
    pub captures_max: usize,
}

impl Default for Limites {
    fn default() -> Self {
        Self {
            fichier_max: 64 << 20,
            decompresse_max: 256 << 20,
            profondeur_max: 32,
            composants_max: 200_000,
            texte_max: 16 << 10,
            captures_max: 8,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErreurAppStream {
    Lecture(String),
    /// Fichier ou décompression au-delà des bornes.
    Taille {
        limite: u64,
    },
    Profondeur,
    TropDeComposants,
    /// `<!DOCTYPE>` ou entité inconnue : refusés.
    Entites,
    Xml(String),
}

impl std::fmt::Display for ErreurAppStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::langue::{t, tf};
        match self {
            Self::Lecture(e) => write!(f, "{e}"),
            Self::Taille { limite } => f.write_str(&tf(
                "au-delà de {} : ignoré",
                &[&crate::erreur::taille(*limite)],
            )),
            Self::Profondeur => f.write_str(t("XML trop profond : ignoré")),
            Self::TropDeComposants => f.write_str(t("trop de composants : ignoré")),
            Self::Entites => f.write_str(t("déclaration d'entités refusée")),
            Self::Xml(e) => f.write_str(&tf("XML invalide : {}", &[e])),
        }
    }
}

/// Icône déclarée par un composant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconeAs {
    /// Nom du thème d'icônes.
    Stock(String),
    /// Fichier local (icône en cache de la collection).
    Locale(PathBuf),
    /// URL distante : téléchargée à la demande, dans le cache des médias.
    Distante(String),
}

/// Composant AppStream lu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Composant {
    pub id: String,
    /// `desktop-application`, `console-application`, `addon`, `font`…
    pub kind: String,
    pub nom: String,
    pub resume: String,
    /// Texte assaini : paragraphes séparés d'une ligne vide, puces « • ».
    pub description: Option<String>,
    pub categories: Vec<String>,
    pub mots_cles: Vec<String>,
    pub licence: Option<String>,
    pub site: Option<String>,
    pub developpeur: Option<String>,
    pub icones: Vec<IconeAs>,
    pub captures: Vec<Capture>,
    /// Paquet natif qui livre le composant (collections de distribution).
    pub pkgname: Option<String>,
    /// Référence Flatpak (`app/org.x.Y/x86_64/stable`).
    pub bundle: Option<String>,
    /// Desktop Entries lancées (`vlc.desktop`).
    pub lanceurs: Vec<String>,
    /// Anciens identifiants déclarés (`<provides><id>`).
    pub fournit: Vec<String>,
}

impl Composant {
    /// Application (mode Applications) ; le reste est technique.
    pub fn est_application(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "desktop-application" | "console-application" | "web-application" | "desktop" | ""
        )
    }
}

/// Collection (ou metainfo seul : `origin` vide).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Collection {
    pub origin: String,
    pub composants: Vec<Composant>,
}

/// Lit un fichier (`.xml` ou `.xml.gz`) dans les bornes. `icones` : dossier
/// des icônes en cache de la collection (`…/icons/<origin>` ou
/// `…/active/icons`), où chercher `<WxH>/<fichier>`.
pub fn lire_fichier(
    chemin: &Path,
    limites: &Limites,
    langue: &str,
    icones: Option<&Path>,
) -> Result<Collection, ErreurAppStream> {
    let xml = lire_borne(chemin, limites)?;
    analyser(&xml, limites, langue, icones)
}

/// Contenu d'un fichier, décompressé si `.gz`, dans les bornes.
pub fn lire_borne(chemin: &Path, limites: &Limites) -> Result<Vec<u8>, ErreurAppStream> {
    let m = std::fs::metadata(chemin).map_err(|e| ErreurAppStream::Lecture(e.to_string()))?;
    if m.len() > limites.fichier_max {
        return Err(ErreurAppStream::Taille {
            limite: limites.fichier_max,
        });
    }
    let f = std::fs::File::open(chemin).map_err(|e| ErreurAppStream::Lecture(e.to_string()))?;
    let gz = chemin.extension().is_some_and(|e| e == "gz");
    let mut flux: Box<dyn Read> = if gz {
        Box::new(flate2::read::GzDecoder::new(f))
    } else {
        Box::new(f)
    };
    let mut v = Vec::new();
    // Un octet de plus que la borne : au-delà, refus (bombe de décompression).
    (&mut flux)
        .take(limites.decompresse_max + 1)
        .read_to_end(&mut v)
        .map_err(|e| ErreurAppStream::Lecture(e.to_string()))?;
    if v.len() as u64 > limites.decompresse_max {
        return Err(ErreurAppStream::Taille {
            limite: limites.decompresse_max,
        });
    }
    Ok(v)
}

/// Texte en cours de lecture et sa langue.
#[derive(Default)]
struct Champ {
    texte: String,
    langue: Option<String>,
    /// Profondeur de l'élément qui l'a ouvert : il se ferme avec lui, pas
    /// avec un `<em>` ou un `<code>` intérieur.
    profondeur: usize,
}

/// Choix d'une traduction : la langue voulue, sinon le texte sans langue.
#[derive(Default)]
struct Traduit {
    defaut: Option<String>,
    voulu: Option<String>,
}

impl Traduit {
    fn poser(&mut self, langue: Option<&str>, voulue: &str, texte: String) {
        match langue {
            None | Some("C") => {
                if self.defaut.is_none() {
                    self.defaut = Some(texte)
                }
            }
            Some(l) if langue_correspond(l, voulue) && self.voulu.is_none() => {
                self.voulu = Some(texte)
            }
            _ => {}
        }
    }

    fn valeur(self) -> Option<String> {
        self.voulu.or(self.defaut)
    }
}

/// `fr`, `fr_FR`, `fr-FR` pour la langue voulue `fr`.
fn langue_correspond(l: &str, voulue: &str) -> bool {
    l == voulue
        || l.strip_prefix(voulue)
            .is_some_and(|r| r.starts_with('_') || r.starts_with('-'))
}

/// Description en cours : blocs par langue.
#[derive(Default)]
struct Description {
    /// (langue, blocs)
    blocs: Vec<(Option<String>, String)>,
}

impl Description {
    fn ajouter(&mut self, langue: Option<String>, bloc: String) {
        self.blocs.push((langue, bloc));
    }

    fn rendre(self, voulue: &str, max: usize) -> Option<String> {
        let a_voulue = self
            .blocs
            .iter()
            .any(|(l, _)| l.as_deref().is_some_and(|l| langue_correspond(l, voulue)));
        let choisis: Vec<&str> = self
            .blocs
            .iter()
            .filter(|(l, _)| match l.as_deref() {
                Some(l) if a_voulue => langue_correspond(l, voulue),
                Some("C") | None => !a_voulue,
                _ => false,
            })
            .map(|(_, b)| b.as_str())
            .collect();
        if choisis.is_empty() {
            return None;
        }
        let mut s = String::new();
        let mut precedent_puce = false;
        for b in choisis {
            let puce = b.starts_with("• ");
            if !s.is_empty() {
                s.push_str(if puce && precedent_puce { "\n" } else { "\n\n" });
            }
            s.push_str(b);
            precedent_puce = puce;
        }
        Some(tronquer(s, max))
    }
}

fn tronquer(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut i = max;
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        s.truncate(i);
        s.push('…');
    }
    s
}

/// Espaces repliés (les textes AppStream sont mis en forme dans le XML).
fn replier(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn attribut(e: &BytesStart, nom: &str) -> Option<String> {
    e.try_get_attribute(nom).ok().flatten().and_then(|a| {
        a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .ok()
            .map(|v| v.into_owned())
    })
}

/// Composant en cours de lecture.
#[derive(Default)]
struct EnCours {
    c: Composant,
    nom: Traduit,
    resume: Traduit,
    description: Description,
    /// Icônes en cache : (largeur, fichier).
    caches: Vec<(u32, String)>,
}

/// Analyse un document : `<components>` (collection) ou `<component>`
/// (metainfo installé).
pub fn analyser(
    xml: &[u8],
    limites: &Limites,
    langue: &str,
    icones: Option<&Path>,
) -> Result<Collection, ErreurAppStream> {
    let mut r = Reader::from_reader(xml);
    r.config_mut().expand_empty_elements = true;
    let mut buf = Vec::new();
    let mut pile: Vec<String> = Vec::new();
    let mut out = Collection::default();
    let mut cour: Option<EnCours> = None;
    let mut champ: Option<Champ> = None;
    // Attributs de l'élément ouvert le plus récent qui comptent.
    let mut icone_type: Option<(String, u32)> = None;
    let mut url_type: Option<String> = None;
    let mut image_type: Option<String> = None;
    let mut launchable_ok = false;
    let mut bundle_ok = false;
    loop {
        let ev = r
            .read_event_into(&mut buf)
            .map_err(|e| ErreurAppStream::Xml(e.to_string()))?;
        match ev {
            Event::DocType(_) => return Err(ErreurAppStream::Entites),
            Event::Start(e) => {
                let nom = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                pile.push(nom);
                if pile.len() > limites.profondeur_max {
                    return Err(ErreurAppStream::Profondeur);
                }
                let chemin: Vec<&str> = pile.iter().map(String::as_str).collect();
                match chemin.as_slice() {
                    ["components"] => out.origin = attribut(&e, "origin").unwrap_or_default(),
                    ["components", "component"] | ["component"] => {
                        if out.composants.len() >= limites.composants_max {
                            return Err(ErreurAppStream::TropDeComposants);
                        }
                        cour = Some(EnCours {
                            c: Composant {
                                kind: attribut(&e, "type").unwrap_or_default(),
                                ..Default::default()
                            },
                            ..Default::default()
                        });
                    }
                    _ => {}
                }
                // Éléments sous le composant (chemin relatif).
                let base = if chemin.first() == Some(&"components") {
                    2
                } else {
                    1
                };
                if cour.is_some() && chemin.len() > base {
                    let rel = &chemin[base..];
                    let lang = attribut(&e, "xml:lang");
                    match rel {
                        ["id"]
                        | ["pkgname"]
                        | ["project_license"]
                        | ["developer_name"]
                        | ["developer", "name"]
                        | ["categories", "category"]
                        | ["keywords", "keyword"]
                        | ["provides", "id"]
                        | ["name"]
                        | ["summary"]
                        | ["description", "p"]
                        | ["description", "ul", "li"]
                        | ["description", "ol", "li"]
                        | ["screenshots", "screenshot", "caption"] => {
                            champ = Some(Champ {
                                texte: String::new(),
                                langue: lang,
                                profondeur: chemin.len(),
                            })
                        }
                        ["icon"] => {
                            icone_type = Some((
                                attribut(&e, "type").unwrap_or_default(),
                                attribut(&e, "width")
                                    .and_then(|w| w.parse().ok())
                                    .unwrap_or(0),
                            ));
                            champ = Some(Champ {
                                profondeur: chemin.len(),
                                ..Champ::default()
                            });
                        }
                        ["url"] => {
                            url_type = attribut(&e, "type");
                            champ = Some(Champ {
                                profondeur: chemin.len(),
                                ..Champ::default()
                            });
                        }
                        ["launchable"] => {
                            launchable_ok = attribut(&e, "type").as_deref() == Some("desktop-id");
                            champ = Some(Champ {
                                profondeur: chemin.len(),
                                ..Champ::default()
                            });
                        }
                        ["bundle"] => {
                            bundle_ok = attribut(&e, "type").as_deref() == Some("flatpak");
                            champ = Some(Champ {
                                profondeur: chemin.len(),
                                ..Champ::default()
                            });
                        }
                        ["screenshots", "screenshot", "image"] => {
                            image_type = attribut(&e, "type");
                            champ = Some(Champ {
                                profondeur: chemin.len(),
                                ..Champ::default()
                            });
                        }
                        ["screenshots", "screenshot"] => {
                            if let Some(ec) = cour.as_mut()
                                && ec.c.captures.len() < limites.captures_max
                            {
                                ec.c.captures.push(Capture {
                                    url: String::new(),
                                    legende: None,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::Text(t) => {
                if let Some(ch) = champ.as_mut() {
                    let s = t
                        .decode()
                        .map_err(|e| ErreurAppStream::Xml(e.to_string()))?;
                    if ch.texte.len() + s.len() <= limites.texte_max {
                        ch.texte.push_str(&s);
                    }
                }
            }
            Event::CData(t) => {
                if let Some(ch) = champ.as_mut() {
                    let s = String::from_utf8_lossy(&t.into_inner()).into_owned();
                    if ch.texte.len() + s.len() <= limites.texte_max {
                        ch.texte.push_str(&s);
                    }
                }
            }
            Event::GeneralRef(g) => {
                let c = if g.is_char_ref() {
                    g.resolve_char_ref()
                        .map_err(|e| ErreurAppStream::Xml(e.to_string()))?
                } else {
                    let nom: &[u8] = &g;
                    match nom {
                        b"amp" => Some('&'),
                        b"lt" => Some('<'),
                        b"gt" => Some('>'),
                        b"quot" => Some('"'),
                        b"apos" => Some('\''),
                        _ => return Err(ErreurAppStream::Entites),
                    }
                };
                if let (Some(ch), Some(c)) = (champ.as_mut(), c) {
                    ch.texte.push(c);
                }
            }
            Event::End(_) => {
                let chemin: Vec<&str> = pile.iter().map(String::as_str).collect();
                let base = if chemin.first() == Some(&"components") {
                    2
                } else {
                    1
                };
                if chemin.len() == base && cour.is_some() {
                    // Fin du composant.
                    let ec = cour.take().expect("composant en cours");
                    if let Some(c) = finir(ec, langue, limites, icones, &out.origin) {
                        out.composants.push(c);
                    }
                } else if chemin.len() > base
                    && let Some(ec) = cour.as_mut()
                {
                    let rel = &chemin[base..];
                    // Un champ se ferme avec l'élément qui l'a ouvert.
                    let ferme = champ.as_ref().is_some_and(|c| c.profondeur == chemin.len());
                    if ferme && let Some(ch) = champ.take() {
                        let texte = replier(&ch.texte);
                        let lang = ch.langue.as_deref();
                        match rel {
                            ["id"] => ec.c.id = texte,
                            ["pkgname"] if ec.c.pkgname.is_none() => ec.c.pkgname = Some(texte),
                            ["project_license"] => ec.c.licence = Some(texte),
                            ["developer_name"] | ["developer", "name"]
                                if ec.c.developpeur.is_none() && lang.is_none() =>
                            {
                                ec.c.developpeur = Some(texte)
                            }
                            ["categories", "category"] => ec.c.categories.push(texte),
                            ["keywords", "keyword"]
                                if lang.is_none()
                                    || lang.is_some_and(|l| langue_correspond(l, langue)) =>
                            {
                                ec.c.mots_cles.push(texte)
                            }
                            ["provides", "id"] => ec.c.fournit.push(texte),
                            ["name"] => ec.nom.poser(lang, langue, texte),
                            ["summary"] => ec.resume.poser(lang, langue, texte),
                            ["description", "p"] => {
                                ec.description.ajouter(ch.langue, texte);
                            }
                            ["description", "ul", "li"] | ["description", "ol", "li"] => {
                                ec.description.ajouter(ch.langue, format!("• {texte}"));
                            }
                            ["icon"] => {
                                if let Some((ty, w)) = icone_type.take() {
                                    match ty.as_str() {
                                        "stock" => ec.c.icones.push(IconeAs::Stock(texte)),
                                        "cached" => ec.caches.push((w, texte)),
                                        "local" if texte.starts_with('/') => {
                                            ec.c.icones.push(IconeAs::Locale(texte.into()))
                                        }
                                        "remote" if texte.starts_with("https://") => {
                                            ec.c.icones.push(IconeAs::Distante(texte))
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            ["url"] => {
                                let web =
                                    texte.starts_with("https://") || texte.starts_with("http://");
                                if url_type.take().as_deref() == Some("homepage") && web {
                                    ec.c.site = Some(texte);
                                }
                            }
                            ["launchable"] if launchable_ok => ec.c.lanceurs.push(texte),
                            ["bundle"] if bundle_ok => ec.c.bundle = Some(texte),
                            ["screenshots", "screenshot", "image"] => {
                                let ty = image_type.take();
                                if let Some(cap) = ec.c.captures.last_mut()
                                    && texte.starts_with("https://")
                                    && (cap.url.is_empty() || ty.as_deref() == Some("source"))
                                {
                                    cap.url = texte;
                                }
                            }
                            ["screenshots", "screenshot", "caption"] => {
                                if let Some(cap) = ec.c.captures.last_mut()
                                    && (lang.is_none()
                                        || lang.is_some_and(|l| langue_correspond(l, langue)))
                                {
                                    cap.legende = Some(texte);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                pile.pop();
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

/// Termine un composant ; `None` sans identifiant ou sans nom.
fn finir(
    mut ec: EnCours,
    langue: &str,
    limites: &Limites,
    icones: Option<&Path>,
    origin: &str,
) -> Option<Composant> {
    let max = limites.texte_max;
    ec.c.nom = tronquer(ec.nom.valeur()?, 256);
    ec.c.resume = tronquer(ec.resume.valeur().unwrap_or_default(), 512);
    ec.c.description = ec.description.rendre(langue, max);
    ec.c.captures.retain(|c| !c.url.is_empty());
    if ec.c.id.is_empty() || ec.c.nom.is_empty() {
        return None;
    }
    // Icônes en cache : la plus proche de 64 px dont le format se lit
    // (les collections Arch sont en JPEG XL : le nom du thème servira).
    // Collections de distribution : `<base>/<origin>/<WxH>/` ; Flatpak :
    // `<base>/<WxH>/`.
    let dossier = icones.map(|b| {
        let o = b.join(origin);
        if !origin.is_empty() && !origin.contains('/') && o.is_dir() {
            o
        } else {
            b.to_path_buf()
        }
    });
    if let Some(dossier) = dossier {
        ec.caches.sort_by_key(|(w, _)| (*w as i64 - 64).abs());
        for (w, f) in &ec.caches {
            if f.contains('/') || f.contains("..") {
                continue;
            }
            let lisible = [".png", ".svg"].iter().any(|e| f.ends_with(e));
            let p = dossier.join(format!("{w}x{w}")).join(f);
            if lisible && p.is_file() {
                ec.c.icones.insert(0, IconeAs::Locale(p));
                break;
            }
        }
    }
    Some(ec.c)
}

// ---------------------------------------------------------------------------
// Desktop Entries

/// Desktop Entry d'application (groupe `[Desktop Entry]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntreeBureau {
    /// Nom du fichier (`vlc.desktop`), son identifiant.
    pub id: String,
    pub nom: String,
    pub resume: String,
    pub icone: Option<String>,
    pub categories: Vec<String>,
    pub mots_cles: Vec<String>,
    /// `NoDisplay` ou `Hidden` : pas une application à montrer.
    pub cachee: bool,
}

/// Analyse une Desktop Entry ; `None` si ce n'est pas une application.
/// Lue selon la spécification, jamais exécutée.
pub fn lire_desktop(id: &str, texte: &str, langue: &str) -> Option<EntreeBureau> {
    let mut e = EntreeBureau {
        id: id.into(),
        ..Default::default()
    };
    let mut groupe = false;
    let mut type_app = false;
    let (mut nom, mut resume) = (Traduit::default(), Traduit::default());
    let mut generique = Traduit::default();
    for l in texte.lines().take(2000) {
        let l = l.trim();
        if l.starts_with('[') {
            groupe = l == "[Desktop Entry]";
            continue;
        }
        if !groupe || l.starts_with('#') {
            continue;
        }
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        let (cle, lang) = match k.split_once('[') {
            Some((c, r)) => (c, r.strip_suffix(']')),
            None => (k, None),
        };
        // Le modificateur `@…` d'une locale n'est pas utilisé.
        let lang = lang.map(|l| l.split('@').next().unwrap_or(l));
        let v = tronquer(v.to_string(), 512);
        match cle {
            "Type" => type_app = v == "Application",
            "Name" => nom.poser(lang, langue, v),
            "Comment" => resume.poser(lang, langue, v),
            "GenericName" => generique.poser(lang, langue, v),
            "Icon" if lang.is_none() && !v.is_empty() => e.icone = Some(v),
            "Categories" if lang.is_none() => {
                e.categories = v
                    .split(';')
                    .filter(|c| !c.is_empty())
                    .map(str::to_string)
                    .collect()
            }
            "Keywords" if lang.is_none_or(|l| langue_correspond(l, langue)) => {
                e.mots_cles = v
                    .split(';')
                    .filter(|c| !c.is_empty())
                    .map(str::to_string)
                    .collect()
            }
            "NoDisplay" | "Hidden" if v == "true" => e.cachee = true,
            _ => {}
        }
    }
    if !type_app {
        return None;
    }
    e.nom = nom.valeur()?;
    e.resume = resume.valeur().or(generique.valeur()).unwrap_or_default();
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLLECTION: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<components version="1.0" origin="archlinux-arch-extra">
  <component type="desktop-application">
    <id>org.videolan.vlc</id>
    <name>VLC</name>
    <name xml:lang="fr">VLC (fr)</name>
    <summary>Media player &amp; framework</summary>
    <summary xml:lang="fr_FR">Lecteur multimédia</summary>
    <description>
      <p>VLC <em>plays</em>
        most files.</p>
      <ul><li>DVD</li><li>Streams &#233;</li></ul>
      <p xml:lang="de">Spielt alles.</p>
    </description>
    <developer><name>VideoLAN</name></developer>
    <pkgname>vlc</pkgname>
    <launchable type="desktop-id">vlc.desktop</launchable>
    <icon type="cached" width="64" height="64">vlc_vlc.jxl</icon>
    <icon type="stock">vlc</icon>
    <url type="homepage">https://www.videolan.org/vlc/</url>
    <url type="bugtracker">javascript:alert(1)</url>
    <categories><category>AudioVideo</category><category>Player</category></categories>
    <keywords><keyword>video</keyword><keyword xml:lang="de">Film</keyword></keywords>
    <provides><id>vlc.desktop</id><mediatype>video/ogg</mediatype></provides>
    <screenshots>
      <screenshot type="default">
        <caption>Main window</caption>
        <image type="thumbnail" width="224">https://img.example/vlc-small.png</image>
        <image type="source">https://img.example/vlc.png</image>
      </screenshot>
      <screenshot><image>file:///etc/passwd</image></screenshot>
    </screenshots>
    <releases><release version="3"><description><p>Not the app</p></description></release></releases>
  </component>
  <component type="addon">
    <id>org.videolan.vlc.plugin</id>
    <name>Plugin</name>
  </component>
  <component type="desktop-application">
    <id>sans.nom</id>
  </component>
</components>
"#;

    fn lire(xml: &str) -> Result<Collection, ErreurAppStream> {
        analyser(xml.as_bytes(), &Limites::default(), "fr", None)
    }

    #[test]
    fn collection_lue_et_traduite() {
        let c = lire(COLLECTION).unwrap();
        assert_eq!(c.origin, "archlinux-arch-extra");
        assert_eq!(c.composants.len(), 2, "le composant sans nom est écarté");
        let v = &c.composants[0];
        assert_eq!(v.id, "org.videolan.vlc");
        assert_eq!(v.nom, "VLC (fr)");
        assert_eq!(v.resume, "Lecteur multimédia", "fr_FR vaut pour fr");
        assert_eq!(
            v.description.as_deref(),
            Some("VLC plays most files.\n\n• DVD\n• Streams é"),
            "texte assaini, sans la description d'une version ni l'allemand"
        );
        assert_eq!(v.developpeur.as_deref(), Some("VideoLAN"));
        assert_eq!(v.pkgname.as_deref(), Some("vlc"));
        assert_eq!(v.lanceurs, ["vlc.desktop"]);
        assert_eq!(v.icones, [IconeAs::Stock("vlc".into())], "jxl ignoré");
        assert_eq!(v.site.as_deref(), Some("https://www.videolan.org/vlc/"));
        assert_eq!(v.categories, ["AudioVideo", "Player"]);
        assert_eq!(v.mots_cles, ["video"]);
        assert_eq!(v.fournit, ["vlc.desktop"]);
        assert_eq!(v.captures.len(), 1, "file:// écarté");
        assert_eq!(v.captures[0].url, "https://img.example/vlc.png");
        assert_eq!(v.captures[0].legende.as_deref(), Some("Main window"));
        assert!(v.est_application());
        assert!(!c.composants[1].est_application());
        // Sans traduction voulue : le texte par défaut.
        let en = analyser(COLLECTION.as_bytes(), &Limites::default(), "en", None).unwrap();
        assert_eq!(en.composants[0].nom, "VLC");
        assert_eq!(en.composants[0].resume, "Media player & framework");
    }

    #[test]
    fn metainfo_seul_et_icone_en_cache() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("64x64")).unwrap();
        std::fs::write(d.path().join("64x64/app.png"), b"png").unwrap();
        let xml = r#"<component type="desktop-application"><id>org.a.App</id><name>App</name>
            <icon type="cached" width="128">app.png</icon><icon type="cached" width="64">app.png</icon>
            <icon type="cached" width="64">../../etc/x.png</icon>
            <bundle type="flatpak">app/org.a.App/x86_64/stable</bundle></component>"#;
        let c = analyser(xml.as_bytes(), &Limites::default(), "fr", Some(d.path())).unwrap();
        assert_eq!(c.origin, "");
        let a = &c.composants[0];
        assert_eq!(a.icones, [IconeAs::Locale(d.path().join("64x64/app.png"))]);
        assert_eq!(a.bundle.as_deref(), Some("app/org.a.App/x86_64/stable"));
    }

    #[test]
    fn deux_applications_de_meme_nom_restent_deux() {
        let xml = r#"<components><component><id>org.a.Notes</id><name>Notes</name></component>
            <component><id>org.b.Notes</id><name>Notes</name></component></components>"#;
        let c = lire(xml).unwrap();
        assert_eq!(c.composants.len(), 2);
        assert_ne!(c.composants[0].id, c.composants[1].id);
    }

    #[test]
    fn entrees_piegees_refusees_sans_plantage() {
        // Entités (bombe « billion laughs », entité externe).
        let bombe = r#"<?xml version="1.0"?><!DOCTYPE lolz [<!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;">]>
            <components><component><id>x</id><name>&lol2;</name></component></components>"#;
        assert_eq!(lire(bombe), Err(ErreurAppStream::Entites));
        let externe = r#"<!DOCTYPE c [<!ENTITY x SYSTEM "file:///etc/passwd">]><component><id>x</id><name>&x;</name></component>"#;
        assert_eq!(lire(externe), Err(ErreurAppStream::Entites));
        let inconnue = "<component><id>x</id><name>&x;</name></component>";
        assert_eq!(lire(inconnue), Err(ErreurAppStream::Entites));
        // Profondeur.
        let profond = format!(
            "<components>{}{}</components>",
            "<a>".repeat(10_000),
            "</a>".repeat(10_000)
        );
        assert_eq!(lire(&profond), Err(ErreurAppStream::Profondeur));
        // Malformé.
        assert!(matches!(
            lire("<components><component><id>x</name>"),
            Err(ErreurAppStream::Xml(_))
        ));
        assert!(lire("").unwrap().composants.is_empty());
        assert!(lire("\u{0}\u{1}garbage").is_err() || lire("\u{0}\u{1}garbage").is_ok());
        // Trop de composants.
        let lim = Limites {
            composants_max: 2,
            ..Default::default()
        };
        let trois = "<components><component><id>a</id><name>a</name></component>\
            <component><id>b</id><name>b</name></component>\
            <component><id>c</id><name>c</name></component></components>";
        assert_eq!(
            analyser(trois.as_bytes(), &lim, "fr", None),
            Err(ErreurAppStream::TropDeComposants)
        );
        // Texte géant tronqué, sans plantage.
        let geant = format!(
            "<component><id>g</id><name>{}</name></component>",
            "x".repeat(1 << 20)
        );
        let g = lire(&geant).unwrap();
        assert!(g.composants.is_empty() || g.composants[0].nom.len() <= 260);
    }

    #[test]
    fn bombe_de_decompression_refusee() {
        use std::io::Write;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("bombe.xml.gz");
        let mut gz = flate2::write::GzEncoder::new(
            std::fs::File::create(&p).unwrap(),
            flate2::Compression::best(),
        );
        let zeros = vec![b' '; 1 << 20];
        for _ in 0..8 {
            gz.write_all(&zeros).unwrap();
        }
        gz.finish().unwrap();
        let lim = Limites {
            decompresse_max: 4 << 20,
            ..Default::default()
        };
        assert_eq!(
            lire_fichier(&p, &lim, "fr", None),
            Err(ErreurAppStream::Taille { limite: 4 << 20 })
        );
        let petit = Limites {
            fichier_max: 10,
            ..Default::default()
        };
        assert!(matches!(
            lire_fichier(&p, &petit, "fr", None),
            Err(ErreurAppStream::Taille { .. })
        ));
    }

    #[test]
    fn desktop_entries() {
        let e = lire_desktop(
            "vlc.desktop",
            "[Desktop Entry]\nType=Application\nName=VLC media player\nName[fr]=Lecteur VLC\n\
             Comment=Read media\nComment[fr_FR@euro]=Lire\nIcon=vlc\nCategories=AudioVideo;Player;\n\
             Keywords=video;\nExec=/usr/bin/vlc --started-from-file %U\n\
             [Desktop Action new]\nName=Ignored\n",
            "fr",
        )
        .unwrap();
        assert_eq!(e.nom, "Lecteur VLC");
        assert_eq!(e.resume, "Lire");
        assert_eq!(e.icone.as_deref(), Some("vlc"));
        assert_eq!(e.categories, ["AudioVideo", "Player"]);
        assert!(!e.cachee);
        let cachee = lire_desktop(
            "x.desktop",
            "[Desktop Entry]\nType=Application\nName=X\nNoDisplay=true\n",
            "fr",
        )
        .unwrap();
        assert!(cachee.cachee);
        assert!(lire_desktop("l.desktop", "[Desktop Entry]\nType=Link\nName=L\n", "fr").is_none());
        assert!(lire_desktop("n.desktop", "[Desktop Entry]\nType=Application\n", "fr").is_none());
    }
}
