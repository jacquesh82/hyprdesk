//! Portail ScreenCast (FDO.31, MLG-428) : le choix de l'écran, de la fenêtre
//! ou de la zone à partager, au thème de hyprdesk.
//!
//! Le flux PipeWire reste produit par xdg-desktop-portal-hyprland (xdph), qui
//! sert l'interface `org.freedesktop.impl.portal.ScreenCast` ; hyprdesk lui
//! fournit son sélecteur par l'option `screencopy:custom_picker_binary` de
//! `xdph.conf` (décision et mesures : `plans/MLG-428.md`). xdph lance ce
//! sélecteur sans argument choisi (seulement `--allow-token` quand
//! `allow_token_by_default` est posé) et lui passe trois listes dans
//! l'environnement :
//!
//! - `XDPH_WINDOW_SHARING_LIST` : `<handle>[HC>]<classe>[HT>]<titre>[HE>]<adresse>[HA>]`
//!   par fenêtre (handle : 32 bits bas de la ressource chez xdph ; adresse :
//!   celle de `hyprctl clients`, en décimal) ;
//! - `XDPH_OUTPUT_SHARING_LIST` : `<longueur>:<nom>:<x>:<y>:<l>:<h>;` par
//!   écran, en coordonnées logiques ;
//! - `XDPH_WORKSPACE_SHARING_LIST_V3` : `<id>[HN>]<lg>:<nom>[HM>]<n>:<lg>:<écran>…[HE>]`.
//!
//! Il lit sur la sortie standard `[SELECTION]<drapeaux>/<choix>` : drapeau
//! `r` (l'application peut reprendre ce partage sans redemander : xdph rend
//! alors un `restore_data` que le frontend garde), choix `screen:<écran>`,
//! `window:<handle>`, `region:<écran>@<x>,<y>,<l>,<h>` (logique, relatif à
//! l'écran) ou `workspace-id:<id>`. Rien sur la sortie : annulé.
//!
//! Ce module ne parle pas au bus et ne lance rien : il lit les listes, forme
//! la sortie, lit celle de slurp, retrouve la fenêtre Hyprland d'une entrée
//! de xdph, et tient le bloc ajouté à `xdph.conf` et le lanceur.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// L'interface servie par xdph, dont hyprdesk sert le dialogue.
pub const SCREENCAST: &str = "org.freedesktop.impl.portal.ScreenCast";
/// Option de `hyprdesk-portal` qui ouvre le sélecteur (le lanceur la passe).
pub const OPTION_SÉLECTEUR: &str = "--selecteur-partage";
/// Nom du lanceur posé par hyprdesk et nommé dans `xdph.conf`.
pub const LANCEUR: &str = "hyprdesk-share-picker";
/// Argument de xdph : le drapeau `r` est proposé coché.
pub const ALLOW_TOKEN: &str = "--allow-token";
/// Marque de la sortie lue par xdph.
pub const MARQUE: &str = "[SELECTION]";
/// Format de slurp pour une zone (écran, puis coordonnées relatives à lui).
pub const FORMAT_SLURP: &str = "%o %X %Y %W %H";
/// Variables d'environnement passées par xdph.
pub const VAR_FENÊTRES: &str = "XDPH_WINDOW_SHARING_LIST";
pub const VAR_ÉCRANS: &str = "XDPH_OUTPUT_SHARING_LIST";
pub const VAR_ESPACES: &str = "XDPH_WORKSPACE_SHARING_LIST_V3";
/// Commentaire qui précède le bloc ajouté par hyprdesk à `xdph.conf`.
pub const COMMENTAIRE: &str = "# hyprdesk : sélecteur du partage d'écran au thème (MLG-428)";

/// Une fenêtre proposée par xdph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fenêtre {
    /// 32 bits bas du handle chez xdph : ce que `window:` rend.
    pub handle: u32,
    pub classe: String,
    pub titre: String,
    /// Adresse Hyprland (`0x…`, comme `hyprctl clients`), si xdph la connaît.
    pub adresse: Option<String>,
}

impl Fenêtre {
    /// Nom affiché : le titre, sinon la classe.
    pub fn nom(&self) -> &str {
        if self.titre.trim().is_empty() {
            &self.classe
        } else {
            &self.titre
        }
    }
}

/// Un écran proposé par xdph (coordonnées logiques).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Écran {
    pub nom: String,
    pub x: i32,
    pub y: i32,
    pub largeur: i32,
    pub hauteur: i32,
}

/// Un espace de travail proposé par xdph (liste V3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Espace {
    pub id: u64,
    pub nom: String,
    pub écrans: Vec<String>,
}

/// Le choix de l'utilisateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choix {
    Écran(String),
    Fenêtre(u32),
    /// Zone d'un écran, relative à lui, en logique.
    Zone {
        écran: String,
        x: u32,
        y: u32,
        largeur: u32,
        hauteur: u32,
    },
    Espace(u64),
}

/// Adresse décimale de xdph → forme de `hyprctl clients` (`0x…`). « 0 »
/// (xdph sans correspondance) ou une valeur illisible : aucune.
pub fn adresse_hypr(décimal: &str) -> Option<String> {
    match décimal.trim().parse::<u64>() {
        Ok(0) | Err(_) => None,
        Ok(n) => Some(format!("0x{n:x}")),
    }
}

/// Fenêtres de `XDPH_WINDOW_SHARING_LIST`, dans l'ordre de xdph. Une entrée
/// tronquée ou au handle illisible est sautée.
pub fn fenêtres(liste: &str) -> Vec<Fenêtre> {
    let mut out = Vec::new();
    for entrée in liste.split("[HA>]") {
        if entrée.is_empty() {
            continue;
        }
        let Some((handle, reste)) = entrée.split_once("[HC>]") else {
            continue;
        };
        let Some((classe, reste)) = reste.split_once("[HT>]") else {
            continue;
        };
        let Some((titre, adresse)) = reste.split_once("[HE>]") else {
            continue;
        };
        let Ok(handle) = handle.trim().parse::<u32>() else {
            continue;
        };
        out.push(Fenêtre {
            handle,
            classe: classe.to_string(),
            titre: titre.to_string(),
            adresse: adresse_hypr(adresse),
        });
    }
    out
}

/// Lit `n` octets de `s` (nom préfixé par sa longueur : il peut contenir `:`).
fn prendre(s: &str, n: usize) -> Option<(&str, &str)> {
    if s.len() < n || !s.is_char_boundary(n) {
        return None;
    }
    Some(s.split_at(n))
}

/// Écrans de `XDPH_OUTPUT_SHARING_LIST`. Une entrée mal formée arrête la
/// lecture (la suite ne peut plus être découpée), une taille nulle est sautée.
pub fn écrans(liste: &str) -> Vec<Écran> {
    let mut out = Vec::new();
    let mut s = liste;
    while !s.is_empty() {
        let Some((lg, reste)) = s.split_once(':') else {
            break;
        };
        let Ok(lg) = lg.parse::<usize>() else { break };
        let Some((nom, reste)) = prendre(reste, lg) else {
            break;
        };
        let Some(reste) = reste.strip_prefix(':') else {
            break;
        };
        let Some((champs, suite)) = reste.split_once(';') else {
            break;
        };
        s = suite;
        let v: Vec<Option<i32>> = champs.split(':').map(|c| c.parse().ok()).collect();
        let [Some(x), Some(y), Some(largeur), Some(hauteur)] = v[..] else {
            continue;
        };
        if nom.is_empty() || largeur <= 0 || hauteur <= 0 {
            continue;
        }
        out.push(Écran {
            nom: nom.to_string(),
            x,
            y,
            largeur,
            hauteur,
        });
    }
    out
}

/// Espaces de `XDPH_WORKSPACE_SHARING_LIST_V3`.
pub fn espaces(liste: &str) -> Vec<Espace> {
    let mut out = Vec::new();
    for entrée in liste.split("[HE>]") {
        let Some((id, reste)) = entrée.split_once("[HN>]") else {
            continue;
        };
        let Some((nom_lg, écrans_lg)) = reste.split_once("[HM>]") else {
            continue;
        };
        let Ok(id) = id.parse::<u64>() else { continue };
        let Some((lg, nom)) = nom_lg.split_once(':') else {
            continue;
        };
        if lg.parse::<usize>().ok() != Some(nom.len()) {
            continue;
        }
        let Some((n, mut s)) = écrans_lg.split_once(':') else {
            continue;
        };
        let Ok(n) = n.parse::<usize>() else { continue };
        let mut noms = Vec::new();
        for _ in 0..n {
            let Some((lg, reste)) = s.split_once(':') else {
                break;
            };
            let Some((nom, suite)) = lg.parse().ok().and_then(|lg| prendre(reste, lg)) else {
                break;
            };
            noms.push(nom.to_string());
            s = suite;
        }
        out.push(Espace {
            id,
            nom: nom.to_string(),
            écrans: noms,
        });
    }
    out
}

/// Sortie rendue à xdph : rien si l'on annule.
pub fn sortie(choix: Option<&Choix>, reprise: bool) -> String {
    let Some(choix) = choix else {
        return String::new();
    };
    let corps = match choix {
        Choix::Écran(nom) => format!("screen:{nom}"),
        Choix::Fenêtre(h) => format!("window:{h}"),
        Choix::Zone {
            écran,
            x,
            y,
            largeur,
            hauteur,
        } => format!("region:{écran}@{x},{y},{largeur},{hauteur}"),
        Choix::Espace(id) => format!("workspace-id:{id}"),
    };
    format!("{MARQUE}{}/{corps}\n", if reprise { "r" } else { "" })
}

/// Relecture d'une sortie, comme xdph la lit (`parsePickerSelection`) : le
/// choix et le drapeau `r`. Sert aux tests et aux essais de bout en bout.
pub fn lire_sortie(s: &str) -> Option<(Choix, bool)> {
    let i = s.find(MARQUE)?;
    let ligne = s[i + MARQUE.len()..].lines().next()?;
    let (drapeaux, choix) = ligne.split_once('/')?;
    Some((choix_de(choix)?, drapeaux.contains('r')))
}

/// Le choix d'une sortie, sans la marque ni les drapeaux.
fn choix_de(choix: &str) -> Option<Choix> {
    if let Some(nom) = choix.strip_prefix("screen:") {
        return (!nom.is_empty()).then(|| Choix::Écran(nom.to_string()));
    }
    if let Some(h) = choix.strip_prefix("window:") {
        return h.parse().ok().map(Choix::Fenêtre);
    }
    if let Some(id) = choix.strip_prefix("workspace-id:") {
        return id.parse().ok().filter(|&id| id != 0).map(Choix::Espace);
    }
    let (écran, géo) = choix.strip_prefix("region:")?.split_once('@')?;
    let v: Vec<u32> = géo
        .split(',')
        .map(|c| c.parse().ok())
        .collect::<Option<_>>()?;
    let [x, y, largeur, hauteur] = v[..] else {
        return None;
    };
    (!écran.is_empty() && largeur > 0 && hauteur > 0).then(|| Choix::Zone {
        écran: écran.to_string(),
        x,
        y,
        largeur,
        hauteur,
    })
}

/// Zone tracée avec slurp ([`FORMAT_SLURP`]) : écran connu de xdph, zone
/// ramenée dans ses bords. Sortie vide (Échap), écran inconnu ou zone vide :
/// aucune.
pub fn zone_de_slurp(sortie: &str, écrans: &[Écran]) -> Option<Choix> {
    let mut champs = sortie.split_whitespace();
    let nom = champs.next()?;
    let v: Vec<i64> = champs.map(|c| c.parse().ok()).collect::<Option<_>>()?;
    let [x, y, l, h] = v[..] else { return None };
    let é = écrans.iter().find(|é| é.nom == nom)?;
    let (lé, hé) = (i64::from(é.largeur), i64::from(é.hauteur));
    let (x0, y0) = (x.clamp(0, lé), y.clamp(0, hé));
    let (x1, y1) = ((x + l).clamp(0, lé), (y + h).clamp(0, hé));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some(Choix::Zone {
        écran: nom.to_string(),
        x: x0 as u32,
        y: y0 as u32,
        largeur: (x1 - x0) as u32,
        hauteur: (y1 - y0) as u32,
    })
}

/// Le client Hyprland (`hyprctl clients -j`) d'une fenêtre de xdph : par
/// l'adresse, sinon par la classe et le titre (première correspondance).
pub fn client_de<'a>(f: &Fenêtre, clients: &'a Value) -> Option<&'a Value> {
    let liste = clients.as_array()?;
    let chaîne = |c: &Value, k: &str| c.get(k).and_then(Value::as_str).map(str::to_string);
    let par_adresse = f.adresse.as_deref().and_then(|adr| {
        liste
            .iter()
            .find(|c| chaîne(c, "address").as_deref() == Some(adr))
    });
    if par_adresse.is_some() {
        return par_adresse;
    }
    liste.iter().find(|c| {
        chaîne(c, "class").as_deref() == Some(f.classe.as_str())
            && chaîne(c, "title").as_deref() == Some(f.titre.as_str())
    })
}

/// L'application qui demande le partage : xdph ne la nomme pas au
/// sélecteur. Elle se lit dans l'arbre du frontend (`busctl tree --list
/// org.freedesktop.portal.Desktop`) : l'expéditeur qui a à la fois une
/// session (`session/<expéditeur>/…`) et une demande en cours
/// (`request/<expéditeur>/…`, celle de SelectSources). Les noms uniques
/// trouvés (`:1.42`), dans l'ordre de l'arbre ; plusieurs : on ne sait pas
/// laquelle.
pub fn demandeurs(arbre: &str) -> Vec<String> {
    const P: &str = "/org/freedesktop/portal/desktop/";
    let expéditeur = |l: &str, genre: &str| -> Option<String> {
        let suite = l.trim().strip_prefix(P)?.strip_prefix(genre)?;
        let (exp, jeton) = suite.split_once('/')?;
        (!jeton.is_empty() && !jeton.contains('/')).then(|| exp.to_string())
    };
    let sessions: Vec<String> = arbre
        .lines()
        .filter_map(|l| expéditeur(l, "session/"))
        .collect();
    let mut out: Vec<String> = Vec::new();
    for l in arbre.lines() {
        if let Some(exp) = expéditeur(l, "request/")
            && sessions.contains(&exp)
            && let Some(nom) = crate::portal_socle::appelant(&format!("{P}request/{exp}/x"))
            && !out.contains(&nom)
        {
            out.push(nom);
        }
    }
    out
}

/// Échelle de `grim` pour une vignette de `largeur` × `hauteur` points d'une
/// surface logique `l` × `h`, nette sur un écran d'échelle 2, jamais plus
/// grande que la surface.
pub fn échelle_vignette(l: i32, h: i32, largeur: f32, hauteur: f32) -> f32 {
    let (l, h) = (l.max(1) as f32, h.max(1) as f32);
    (2.0 * largeur / l).min(2.0 * hauteur / h).clamp(0.05, 1.0)
}

/// Tuile choisie au clavier parmi `n` : la suivante (ou la précédente),
/// sans tourner en rond ; sans choix, la première (ou la dernière).
pub fn voisine(ici: Option<usize>, n: usize, suivante: bool) -> Option<usize> {
    if n == 0 {
        return None;
    }
    Some(match (ici, suivante) {
        (None, true) => 0,
        (None, false) => n - 1,
        (Some(i), true) => (i + 1).min(n - 1),
        (Some(i), false) => i.saturating_sub(1),
    })
}

/// xdph propose-t-il la reprise cochée (`--allow-token`) ?
pub fn reprise_par_défaut(args: &[String]) -> bool {
    args.iter().any(|a| a == ALLOW_TOKEN)
}

// --- xdph.conf ------------------------------------------------------------

/// Qui choisit, d'après `xdph.conf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sélecteur {
    /// Rien de posé : le sélecteur Qt de xdph (`hyprland-share-picker`).
    Xdph,
    /// Le lanceur de hyprdesk (chemin écrit).
    Hyprdesk(String),
    /// Un autre programme, posé par l'utilisateur : jamais remplacé.
    Autre(String),
}

/// Valeur d'une ligne hyprlang, commentaire retiré (`##` vaut `#`).
fn valeur(v: &str) -> String {
    let mut out = String::new();
    let mut it = v.chars().peekable();
    while let Some(c) = it.next() {
        if c == '#' {
            if it.peek() == Some(&'#') {
                it.next();
                out.push('#');
                continue;
            }
            break;
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// Valeur de `custom_picker_binary` posée dans `xdph.conf` (la dernière
/// l'emporte, dans un bloc `screencopy { }` ou en `screencopy:…`), vide si
/// aucune.
pub fn sélecteur_posé(conf: &str) -> String {
    let mut pile: Vec<String> = Vec::new();
    let mut posé = String::new();
    for ligne in conf.lines() {
        let l = ligne.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some(cat) = l.strip_suffix('{') {
            pile.push(cat.trim().to_string());
            continue;
        }
        if l.starts_with('}') {
            pile.pop();
            continue;
        }
        let Some((clé, v)) = l.split_once('=') else {
            continue;
        };
        let mut chemin = pile.clone();
        chemin.extend(clé.trim().split(':').map(|s| s.trim().to_string()));
        if chemin == ["screencopy", "custom_picker_binary"] {
            posé = valeur(v);
        }
    }
    posé
}

/// État du sélecteur d'après le contenu de `xdph.conf` (absent : `None`).
pub fn sélecteur(conf: Option<&str>) -> Sélecteur {
    let v = conf.map(sélecteur_posé).unwrap_or_default();
    if v.is_empty() {
        Sélecteur::Xdph
    } else if est_le_lanceur(&v) {
        Sélecteur::Hyprdesk(v)
    } else {
        Sélecteur::Autre(v)
    }
}

/// Le chemin désigne-t-il le lanceur de hyprdesk ?
fn est_le_lanceur(v: &str) -> bool {
    Path::new(v).file_name().and_then(|n| n.to_str()) == Some(LANCEUR)
}

/// Bloc ajouté à `xdph.conf`.
pub fn bloc(lanceur: &Path) -> String {
    format!(
        "{COMMENTAIRE}\nscreencopy {{\n    custom_picker_binary = {}\n}}\n",
        lanceur.display()
    )
}

/// Nouveau contenu de `xdph.conf` pour que le sélecteur de hyprdesk soit
/// lancé ; `None` s'il n'y a rien à écrire (déjà posé, ou un autre
/// programme choisi par l'utilisateur). Un bloc de hyprdesk au chemin
/// ancien est mis à jour ; tout le reste du fichier est gardé.
pub fn conf_avec_hyprdesk(conf: Option<&str>, lanceur: &Path) -> Option<String> {
    let voulu = lanceur.display().to_string();
    match sélecteur(conf) {
        Sélecteur::Autre(_) => None,
        Sélecteur::Hyprdesk(v) if v == voulu => None,
        Sélecteur::Hyprdesk(ancien) => {
            let conf = conf.unwrap_or_default();
            let mut out = String::new();
            for ligne in conf.split_inclusive('\n') {
                let (clé, v) = ligne.split_once('=').unwrap_or((ligne, ""));
                if clé.trim().ends_with("custom_picker_binary") && valeur(v) == ancien {
                    let fin = if ligne.ends_with('\n') { "\n" } else { "" };
                    out.push_str(&format!("{}= {voulu}{fin}", clé));
                } else {
                    out.push_str(ligne);
                }
            }
            Some(out)
        }
        Sélecteur::Xdph => {
            let mut out = conf.unwrap_or_default().to_string();
            if !out.is_empty() {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push('\n');
            }
            out.push_str(&bloc(lanceur));
            Some(out)
        }
    }
}

/// Lanceur nommé dans `xdph.conf` : xdph ne passe aucun argument choisi.
pub fn script_lanceur(socle: &Path) -> String {
    let chemin = socle.display().to_string().replace('\'', r"'\''");
    format!(
        "#!/bin/sh\n# hyprdesk : sélecteur du partage d'écran, lancé par \
         xdg-desktop-portal-hyprland (MLG-428).\nexec '{chemin}' {OPTION_SÉLECTEUR} \"$@\"\n"
    )
}

fn dossier(var: &str, défaut: &str) -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(défaut))
}

/// `xdph.conf` tel que xdph le cherche : `$XDG_CONFIG_HOME/hypr/xdph.conf`,
/// sinon `~/.config/hypr/xdph.conf`.
pub fn chemin_conf() -> PathBuf {
    dossier("XDG_CONFIG_HOME", ".config").join("hypr/xdph.conf")
}

/// Lanceur posé par hyprdesk : `$XDG_DATA_HOME/hyprdesk/hyprdesk-share-picker`.
pub fn chemin_lanceur() -> PathBuf {
    dossier("XDG_DATA_HOME", ".local/share")
        .join("hyprdesk")
        .join(LANCEUR)
}

// --- Pose -----------------------------------------------------------------

/// Suffixe de la copie de `xdph.conf` faite avant la première écriture.
const BAK: &str = ".avant-hyprdesk.bak";

/// La pose est-elle faite au démarrage du démon ? Oui depuis la fin de
/// MLG-428 (étape 5) : le lanceur et le bloc de `xdph.conf` sont posés à
/// chaque démarrage (rien s'ils sont déjà là, jamais à la place d'un
/// sélecteur choisi par l'utilisateur), xdph relancé sans partage en cours.
pub const POSÉ_AU_DÉMARRAGE: bool = true;

/// Ce que [`poser`] a fait.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pose {
    /// Le lanceur a été écrit (neuf, ou le socle a changé de chemin).
    pub lanceur: bool,
    /// `xdph.conf` a été écrit : xdph doit le relire.
    pub conf: bool,
    /// Copie faite avant d'écrire un `xdph.conf` déjà là.
    pub copie: Option<PathBuf>,
    /// Un autre sélecteur, choisi par l'utilisateur, est posé : rien écrit.
    pub autre: Option<String>,
}

/// La copie de sauvegarde d'un fichier (`<fichier>.avant-hyprdesk.bak`).
pub fn copie_de(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(BAK);
    PathBuf::from(s)
}

fn lire(p: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(p) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Pose le lanceur (`lanceur`, qui lance le socle `socle` en mode
/// sélecteur) puis le bloc de hyprdesk dans `xdph.conf` (`conf`), sans rien
/// écraser : un sélecteur choisi par l'utilisateur est gardé (rien n'est
/// écrit, ni lanceur ni fichier), un `xdph.conf` déjà là est copié une fois
/// en `.avant-hyprdesk.bak` avant d'être écrit, et seul le bloc de hyprdesk
/// y change. Le lanceur passe d'abord : le fichier ne nomme jamais un
/// lanceur absent. Écrit en place (un fichier en lien symbolique le reste).
pub fn poser(conf: &Path, lanceur: &Path, socle: &Path) -> std::io::Result<Pose> {
    use std::os::unix::fs::PermissionsExt;
    let avant = lire(conf)?;
    let mut pose = Pose::default();
    if let Sélecteur::Autre(v) = sélecteur(avant.as_deref()) {
        pose.autre = Some(v);
        return Ok(pose);
    }
    let script = script_lanceur(socle);
    let exécutable = std::fs::metadata(lanceur)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false);
    if lire(lanceur)?.as_deref() != Some(script.as_str()) || !exécutable {
        if let Some(d) = lanceur.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(lanceur, &script)?;
        std::fs::set_permissions(lanceur, std::fs::Permissions::from_mode(0o755))?;
        pose.lanceur = true;
    }
    if let Some(neuf) = conf_avec_hyprdesk(avant.as_deref(), lanceur) {
        if avant.is_some() {
            let copie = copie_de(conf);
            if !copie.exists() {
                std::fs::copy(conf, &copie)?;
                pose.copie = Some(copie);
            }
        } else if let Some(d) = conf.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(conf, neuf)?;
        pose.conf = true;
    }
    Ok(pose)
}

/// Un horodatage de `systemctl show --timestamp=unix` (`@1795891588`), en
/// secondes ; vide ou `n/a` : `None`.
pub fn horodatage_systemd(s: &str) -> Option<u64> {
    s.trim().strip_prefix('@')?.parse().ok()
}

/// xdph doit-il être relancé pour lire `xdph.conf` ? Seulement s'il tourne
/// et a démarré avant la dernière écriture du fichier (il ne le lit qu'à son
/// démarrage). Les deux en secondes depuis l'époque.
pub fn à_relire(xdph_démarré: Option<u64>, conf_écrite: Option<u64>) -> bool {
    matches!((xdph_démarré, conf_écrite), (Some(d), Some(e)) if d < e)
}

/// Le relevé que la ligne « Partage d'écran » de doctor met en mots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct État {
    /// La version de xdph (`xdg-desktop-portal-hyprland --version`), `None`
    /// s'il n'est pas installé.
    pub xdph: Option<String>,
    /// Le sélecteur nommé par `xdph.conf`.
    pub sélecteur: Sélecteur,
    /// Le lanceur nommé existe et est exécutable.
    pub lanceur: bool,
    /// xdph tourne depuis avant la pose : il lira le fichier à son prochain
    /// démarrage.
    pub à_relire: bool,
    /// grim (vignettes) et slurp (zone) installés.
    pub grim: bool,
    pub slurp: bool,
}

/// Version lue dans la sortie de `xdg-desktop-portal-hyprland --version`
/// (« xdg-desktop-portal-hyprland v1.5.0 »).
pub fn version_xdph(sortie: &str) -> Option<String> {
    sortie
        .lines()
        .find_map(|l| l.trim().strip_prefix("xdg-desktop-portal-hyprland "))
        .map(|v| v.trim().trim_start_matches('v').to_string())
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Relevé sur xdph 1.5.0 (banc de MLG-428, Hyprland imbriqué).
    const FENÊTRES: &str = "194162096[HC>]hyprland-donate-screen[HT>]Hyprland Updated[HE>]94533296160272[HA>]194410048[HC>]essai428[HT>]fenetre un[HE>]94533309314848[HA>]194422480[HC>]essai428[HT>]fenetre deux[HE>]94533309173696[HA>]";

    #[test]
    fn fenêtres_de_xdph() {
        let f = fenêtres(FENÊTRES);
        assert_eq!(f.len(), 3);
        assert_eq!(
            f[2],
            Fenêtre {
                handle: 194422480,
                classe: "essai428".into(),
                titre: "fenetre deux".into(),
                adresse: Some("0x55fa40500fc0".into()),
            }
        );
        assert_eq!(f[2].nom(), "fenetre deux");
        // Liste vide (xdph sans export de fenêtres), entrée tronquée, handle
        // illisible, adresse inconnue (0).
        assert!(fenêtres("").is_empty());
        assert!(fenêtres("12[HC>]a[HT>]b[HA>]").is_empty());
        assert!(fenêtres("x[HC>]a[HT>]b[HE>]1[HA>]").is_empty());
        let f = fenêtres("7[HC>]kitty[HT>] [HE>]0[HA>]");
        assert_eq!(f[0].adresse, None);
        assert_eq!(f[0].nom(), "kitty");
    }

    #[test]
    fn écrans_de_xdph() {
        assert_eq!(
            écrans("9:WAYLAND-1:0:0:768:504;"),
            vec![Écran {
                nom: "WAYLAND-1".into(),
                x: 0,
                y: 0,
                largeur: 768,
                hauteur: 504
            }]
        );
        // Nom avec « : » (longueur en tête), position négative, deux écrans ;
        // une taille nulle est sautée, une entrée cassée arrête la lecture.
        let é = écrans("4:a:b1:-1920:0:1920:1080;4:DP-2:0:0:0:1080;4:DP-3:0:0:10:10;");
        assert_eq!(é.len(), 2);
        assert_eq!(é[0].nom, "a:b1");
        assert_eq!(é[0].x, -1920);
        assert_eq!(é[1].nom, "DP-3");
        assert!(écrans("40:DP-1:0:0:1:1;").is_empty());
        assert!(écrans("").is_empty());
    }

    #[test]
    fn espaces_de_xdph() {
        let e = espaces("1[HN>]1:1[HM>]1:9:WAYLAND-1[HE>]");
        assert_eq!(
            e,
            vec![Espace {
                id: 1,
                nom: "1".into(),
                écrans: vec!["WAYLAND-1".into()]
            }]
        );
        let e = espaces("3[HN>]5:a[HE>][HM>]2:4:DP-1:4:DP-2[HE>]9[HN>]1:x[HM>]0:[HE>]");
        // « a[HE> » contient une marque : la longueur ne concorde plus, sauté.
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].id, 9);
        assert!(e[0].écrans.is_empty());
    }

    #[test]
    fn sortie_relue_comme_xdph() {
        let cas = [
            (Choix::Écran("DP-1".into()), "[SELECTION]r/screen:DP-1\n"),
            (Choix::Fenêtre(194422480), "[SELECTION]/window:194422480\n"),
            (
                Choix::Zone {
                    écran: "WAYLAND-1".into(),
                    x: 10,
                    y: 20,
                    largeur: 300,
                    hauteur: 200,
                },
                "[SELECTION]r/region:WAYLAND-1@10,20,300,200\n",
            ),
            (Choix::Espace(4), "[SELECTION]/workspace-id:4\n"),
        ];
        for (i, (c, attendu)) in cas.into_iter().enumerate() {
            let r = i % 2 == 0;
            let s = sortie(Some(&c), r);
            assert_eq!(s, attendu);
            assert_eq!(lire_sortie(&s), Some((c, r)));
        }
        assert_eq!(sortie(None, true), "");
        assert_eq!(lire_sortie(""), None);
        assert_eq!(lire_sortie("[SELECTION]/region:DP-1@1,2,0,4"), None);
        assert_eq!(lire_sortie("[SELECTION]/workspace-id:0"), None);
        assert_eq!(lire_sortie("[SELECTION]/screen:"), None);
        assert_eq!(lire_sortie("[SELECTION]screen:DP-1"), None);
    }

    #[test]
    fn zone_de_slurp_dans_l_écran() {
        let é = écrans("9:WAYLAND-1:0:0:768:504;4:DP-2:768:0:1920:1080;");
        assert_eq!(
            zone_de_slurp("DP-2 10 20 300 200\n", &é),
            Some(Choix::Zone {
                écran: "DP-2".into(),
                x: 10,
                y: 20,
                largeur: 300,
                hauteur: 200
            })
        );
        // Débordement ramené au bord ; zone hors écran, écran inconnu, Échap.
        assert_eq!(
            zone_de_slurp("WAYLAND-1 -5 400 900 200", &é),
            Some(Choix::Zone {
                écran: "WAYLAND-1".into(),
                x: 0,
                y: 400,
                largeur: 768,
                hauteur: 104
            })
        );
        assert_eq!(zone_de_slurp("WAYLAND-1 800 0 10 10", &é), None);
        assert_eq!(zone_de_slurp("HDMI-A-1 0 0 10 10", &é), None);
        assert_eq!(zone_de_slurp("", &é), None);
        assert_eq!(zone_de_slurp("DP-2 1 2 3", &é), None);
    }

    #[test]
    fn client_hyprland_d_une_fenêtre() {
        let clients = serde_json::json!([
            {"address": "0x55fa40523720", "class": "essai428", "title": "fenetre un", "stableId": "a"},
            {"address": "0x55fa40500fc0", "class": "essai428", "title": "fenetre deux", "stableId": "b"},
        ]);
        let f = fenêtres(FENÊTRES);
        assert_eq!(client_de(&f[2], &clients).unwrap()["stableId"], "b");
        assert_eq!(client_de(&f[1], &clients).unwrap()["stableId"], "a");
        assert_eq!(client_de(&f[0], &clients), None);
        // Sans adresse : classe et titre.
        let sans = Fenêtre {
            adresse: None,
            ..f[2].clone()
        };
        assert_eq!(client_de(&sans, &clients).unwrap()["stableId"], "b");
        assert_eq!(client_de(&sans, &serde_json::json!({})), None);
    }

    #[test]
    fn application_qui_demande() {
        let arbre = "/\n/org/freedesktop/portal/desktop\n\
            /org/freedesktop/portal/desktop/request\n\
            /org/freedesktop/portal/desktop/request/1_42\n\
            /org/freedesktop/portal/desktop/request/1_42/webrtc7\n\
            /org/freedesktop/portal/desktop/request/1_50/gtk1\n\
            /org/freedesktop/portal/desktop/session\n\
            /org/freedesktop/portal/desktop/session/1_42\n\
            /org/freedesktop/portal/desktop/session/1_42/webrtc_session3\n";
        // 1_50 (un dialogue de fichiers en cours) n'a pas de session.
        assert_eq!(demandeurs(arbre), vec![":1.42".to_string()]);
        let deux = format!(
            "{arbre}/org/freedesktop/portal/desktop/session/1_50/s\n\
             /org/freedesktop/portal/desktop/request/1_42/autre\n"
        );
        assert_eq!(
            demandeurs(&deux),
            vec![":1.42".to_string(), ":1.50".to_string()]
        );
        assert!(demandeurs("").is_empty());
        // Une session sans demande en cours (partage déjà lancé) ne compte pas.
        assert!(demandeurs("/org/freedesktop/portal/desktop/session/1_42/s\n").is_empty());
    }

    #[test]
    fn échelle_des_vignettes() {
        // Écran 1920 × 1080 dans 200 × 120 : 0,208 (net à l'échelle 2).
        assert!((échelle_vignette(1920, 1080, 200.0, 120.0) - 0.2083).abs() < 1e-3);
        // Petite fenêtre : jamais au-delà de 1 ; taille nulle : bornée.
        assert_eq!(échelle_vignette(100, 50, 200.0, 120.0), 1.0);
        assert_eq!(échelle_vignette(0, 0, 200.0, 120.0), 1.0);
        assert_eq!(échelle_vignette(100_000, 100_000, 200.0, 120.0), 0.05);
    }

    #[test]
    fn tuile_voisine_au_clavier() {
        assert_eq!(voisine(None, 0, true), None);
        assert_eq!(voisine(None, 3, true), Some(0));
        assert_eq!(voisine(None, 3, false), Some(2));
        assert_eq!(voisine(Some(1), 3, true), Some(2));
        assert_eq!(voisine(Some(2), 3, true), Some(2));
        assert_eq!(voisine(Some(0), 3, false), Some(0));
    }

    #[test]
    fn reprise_proposée() {
        assert!(reprise_par_défaut(&["--allow-token".into()]));
        assert!(!reprise_par_défaut(&[]));
    }

    #[test]
    fn sélecteur_lu_dans_xdph_conf() {
        assert_eq!(sélecteur(None), Sélecteur::Xdph);
        assert_eq!(
            sélecteur(Some("screencopy {\n max_fps = 30\n}\n")),
            Sélecteur::Xdph
        );
        let l = "/home/u/.local/share/hyprdesk/hyprdesk-share-picker";
        let conf = format!("screencopy {{\n  max_fps = 30\n}}\n{}", bloc(Path::new(l)));
        assert_eq!(sélecteur(Some(&conf)), Sélecteur::Hyprdesk(l.into()));
        // Forme « catégorie:clé », commentaire en fin de ligne, la dernière
        // valeur l'emporte, une valeur vide revient au sélecteur de xdph.
        assert_eq!(
            sélecteur(Some(
                "screencopy:custom_picker_binary = /usr/bin/x # mien\n"
            )),
            Sélecteur::Autre("/usr/bin/x".into())
        );
        assert_eq!(
            sélecteur(Some(&format!(
                "{conf}screencopy {{\ncustom_picker_binary =\n}}\n"
            ))),
            Sélecteur::Xdph
        );
        // Une autre catégorie ne compte pas ; `##` garde un dièse.
        assert_eq!(
            sélecteur(Some("general {\ncustom_picker_binary = /x\n}\n")),
            Sélecteur::Xdph
        );
        assert_eq!(
            sélecteur_posé("screencopy {\ncustom_picker_binary = /a##b\n}"),
            "/a#b"
        );
    }

    #[test]
    fn bloc_ajouté_sans_écraser() {
        let l = Path::new("/d/hyprdesk/hyprdesk-share-picker");
        // Fichier absent : le bloc seul.
        let neuf = conf_avec_hyprdesk(None, l).unwrap();
        assert_eq!(neuf, bloc(l));
        assert_eq!(
            sélecteur(Some(&neuf)),
            Sélecteur::Hyprdesk(l.display().to_string())
        );
        // Déjà posé : rien à écrire.
        assert_eq!(conf_avec_hyprdesk(Some(&neuf), l), None);
        // Réglages de l'utilisateur gardés, bloc ajouté à la fin.
        let sien = "screencopy {\n    max_fps = 30\n}";
        let c = conf_avec_hyprdesk(Some(sien), l).unwrap();
        assert!(c.starts_with("screencopy {\n    max_fps = 30\n}\n\n# hyprdesk"));
        assert!(c.ends_with(&bloc(l)));
        // Un autre sélecteur choisi par l'utilisateur : jamais remplacé.
        let autre = "screencopy {\ncustom_picker_binary = /usr/bin/mien\n}\n";
        assert_eq!(conf_avec_hyprdesk(Some(autre), l), None);
        // Le lanceur de hyprdesk à un ancien chemin : seule sa ligne change.
        let ancien = format!(
            "{sien}\n{}",
            bloc(Path::new("/vieux/hyprdesk-share-picker"))
        );
        let c = conf_avec_hyprdesk(Some(&ancien), l).unwrap();
        assert_eq!(c, format!("{sien}\n{}", bloc(l)));
    }

    #[test]
    fn lanceur_et_chemins() {
        let s = script_lanceur(Path::new("/home/u/.local/bin/hyprdesk-portal"));
        assert!(s.starts_with("#!/bin/sh\n"));
        assert!(
            s.ends_with("exec '/home/u/.local/bin/hyprdesk-portal' --selecteur-partage \"$@\"\n")
        );
        let s = script_lanceur(Path::new("/a'b/hyprdesk-portal"));
        assert!(s.contains("exec '/a'\\''b/hyprdesk-portal'"));
        assert!(chemin_conf().ends_with("hypr/xdph.conf"));
        assert!(chemin_lanceur().ends_with("hyprdesk/hyprdesk-share-picker"));
    }

    #[test]
    fn pose_du_lanceur_et_de_xdph_conf() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("hyprdesk-xdph-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let conf = d.join("config/hypr/xdph.conf");
        let lanceur = d.join("data/hyprdesk").join(LANCEUR);
        let socle = Path::new("/home/u/.local/bin/hyprdesk-portal");
        // Rien de posé : lanceur exécutable, fichier créé, pas de copie.
        let p = poser(&conf, &lanceur, socle).unwrap();
        assert!(
            p.lanceur && p.conf && p.copie.is_none() && p.autre.is_none(),
            "{p:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&lanceur).unwrap(),
            script_lanceur(socle)
        );
        let mode = std::fs::metadata(&lanceur).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), bloc(&lanceur));
        // Déjà posé : rien d'écrit, xdph n'a rien à relire.
        assert_eq!(poser(&conf, &lanceur, socle).unwrap(), Pose::default());
        // Le socle change de chemin : seul le lanceur est réécrit.
        let p = poser(&conf, &lanceur, Path::new("/usr/bin/hyprdesk-portal")).unwrap();
        assert!(p.lanceur && !p.conf, "{p:?}");
        // Un xdph.conf de l'utilisateur : copié une fois, ses réglages gardés.
        let sien = "screencopy {\n    max_fps = 30\n}\n";
        std::fs::write(&conf, sien).unwrap();
        let p = poser(&conf, &lanceur, socle).unwrap();
        assert!(p.conf, "{p:?}");
        assert_eq!(p.copie.as_deref(), Some(copie_de(&conf).as_path()));
        assert_eq!(std::fs::read_to_string(copie_de(&conf)).unwrap(), sien);
        let écrit = std::fs::read_to_string(&conf).unwrap();
        assert!(écrit.starts_with(sien) && écrit.ends_with(&bloc(&lanceur)));
        // Copie jamais refaite : la première version de l'utilisateur reste.
        std::fs::write(&conf, "general {\n}\n").unwrap();
        let p = poser(&conf, &lanceur, socle).unwrap();
        assert!(p.conf && p.copie.is_none(), "{p:?}");
        assert_eq!(std::fs::read_to_string(copie_de(&conf)).unwrap(), sien);
        // Un autre sélecteur choisi : rien d'écrit, ni fichier ni lanceur.
        let autre = "screencopy {\ncustom_picker_binary = /usr/bin/mien\n}\n";
        std::fs::write(&conf, autre).unwrap();
        std::fs::remove_file(&lanceur).unwrap();
        let p = poser(&conf, &lanceur, socle).unwrap();
        assert_eq!(p.autre.as_deref(), Some("/usr/bin/mien"));
        assert!(!p.conf && !p.lanceur);
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), autre);
        assert!(!lanceur.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn relecture_par_xdph() {
        assert_eq!(horodatage_systemd("@1795891588\n"), Some(1795891588));
        assert_eq!(horodatage_systemd(""), None);
        assert_eq!(horodatage_systemd("n/a"), None);
        // xdph lancé avant l'écriture : à relancer ; après, ou absent, non.
        assert!(à_relire(Some(100), Some(200)));
        assert!(!à_relire(Some(200), Some(200)));
        assert!(!à_relire(Some(300), Some(200)));
        assert!(!à_relire(None, Some(200)));
        assert!(!à_relire(Some(100), None));
        assert_eq!(
            version_xdph("xdg-desktop-portal-hyprland v1.5.0\n").as_deref(),
            Some("1.5.0")
        );
        assert_eq!(version_xdph("autre chose\n"), None);
        assert_eq!(version_xdph(""), None);
    }
}
