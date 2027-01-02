//! Les réglages du compositeur, rangés dans `kinesis.db`.
//!
//! Sur Hyprland, chaque page de Réglages écrit un fichier Lua (`appearance.lua`,
//! `rules.lua`…) que `hyprland.lua` charge. Kinesis n'a que sa base : les mêmes
//! appels y deviennent des **déclarations** nommées (`setting`, `window_rule`,
//! `env`…), par sa socket ([`crate::kinesis_db`]). Rien n'est alors écrit dans
//! `~/.config/kinesis`.
//!
//! Ce qui était un fichier est ici un **groupe**. Le domaine [`DOMAINE`] retient
//! les noms que chaque groupe a déclarés : ce qu'une page ne règle plus est
//! oublié, ce que d'autres programmes ont déclaré n'est jamais touché.
//!
//! Le Lua que produisent les pages reste le seul langage commun : il est exécuté
//! par [`crate::hyprsrc`], qui en relève les appels, puis traduit ici. Les noms
//! des réglages viennent de la table de Kinesis (`crates/kinesis/src/hl.rs`),
//! recopiée dans `declarations/reglages.txt`.

pub mod raccourcis;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::hyprwrite::Change;
use crate::kinesis_db::{Base, Declaration, Depot, Echec, Faute, Lot};

/// Le domaine où sont retenus les noms déclarés par chaque groupe.
const DOMAINE: &str = "desktop.compositor";
const VERSION: u32 = 1;

/// Les groupes, du nom des fichiers qu'ils remplacent.
const GROUPES: &[&str] = &[
    "env",
    "appearance",
    "animations",
    "layouts",
    "rules",
    "system",
    crate::genfiles::ENTREES,
];

/// Page Clavier et souris (`inputs.lua` sur Hyprland).
pub const ENTREES: &str = "inputs";
/// Page Écrans (`monitors.lua`).
const ECRANS: &str = "monitors";
/// Page Démarrage automatique (`autostart.lua`).
const DEMARRAGE: &str = "autostart";
/// La liste de cette page, lignes coupées comprises : [active, commande].
const DEMARRAGE_LISTE: &str = "autostart.list";
/// Une disposition d'écrans revient d'elle-même au bout de ces secondes. Plus
/// long que le compte à rebours de la page, qui la rend le premier.
const ECRANS_SECONDES: u32 = 20;

/// Une sorte et un nom : ce qu'une déclaration remplace.
type Cle = (String, String);

/// Ce que vaut un Lua pour Kinesis.
#[derive(Debug, Default, PartialEq)]
pub struct Traduction {
    pub declarations: BTreeMap<Cle, Value>,
    /// Ce qu'il demande et que Kinesis ne sait pas faire.
    pub sans_effet: Vec<String>,
    /// Un réglage qu'il connaît, mais pas avec cette valeur : à dire sur la page.
    pub impossibles: Vec<String>,
}

/// Comment une option d'Hyprland devient un réglage de Kinesis.
#[derive(Clone, Copy)]
enum Passage {
    Tel,
    Logique,
    Degrade,
    Couleur,
    /// La même, ou -1 : celle d'un autre réglage.
    CouleurOuRien,
    Ecart,
    Cote,
    Suivi,
    Decalage,
}

fn reglage(option: &str) -> Option<(&'static str, Passage)> {
    include_str!("declarations/reglages.txt")
        .lines()
        .find_map(|l| {
            let mut mots = l.split(' ');
            (mots.next()? == option).then_some(())?;
            let nom = mots.next()?;
            Some((
                nom,
                match mots.next()? {
                    "tel" => Passage::Tel,
                    "logique" => Passage::Logique,
                    "degrade" => Passage::Degrade,
                    "couleur" => Passage::Couleur,
                    "couleur?" => Passage::CouleurOuRien,
                    "ecart" => Passage::Ecart,
                    "cote" => Passage::Cote,
                    "suivi" => Passage::Suivi,
                    "decalage" => Passage::Decalage,
                    _ => return None,
                },
            ))
        })
}

/// Sans objet : Kinesis n'a ni logo, ni nouvelles, ni avertissement à taire.
const SANS_OBJET: &[&str] = &[
    "misc.disable_hyprland_logo",
    "misc.disable_splash_rendering",
    "misc.disable_hyprland_guiutils_check",
    "misc.disable_xdg_env_checks",
    "misc.disable_watchdog_warning",
    "misc.force_default_wallpaper",
    "ecosystem.",
    "cursor.no_hardware_cursors",
];

/// Ce que Kinesis ne fait pas est déjà éteint chez lui.
fn eteint(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => true,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        _ => false,
    }
}

/// `#rrggbb`, ou `#rrggbbaa` si `alpha` ou si la couleur est translucide.
fn couleur(v: &Value, alpha: bool) -> Option<String> {
    let crate::config::Rgba(r, g, b, a) = crate::config::Rgba::parse(v.as_str()?)?;
    let rvb = format!("#{r:02x}{g:02x}{b:02x}");
    Some(if alpha || a != 255 {
        format!("{rvb}{a:02x}")
    } else {
        rvb
    })
}

/// La valeur que prend le réglage de Kinesis ; `None` s'il ne sait pas la dire.
fn valeur(nom: &str, passage: Passage, v: &Value) -> Option<Value> {
    let entier = |v: &Value| v.as_f64().map(|n| n.round() as i64);
    match passage {
        Passage::Tel if nom == "windows.layout" => {
            let connus = crate::compositeur::Compositeur::Kinesis.rangements();
            connus.contains(&v.as_str()?).then(|| v.clone())
        }
        Passage::Tel => Some(v.clone()),
        Passage::Logique => Some(match v.as_f64() {
            Some(n) => json!(n != 0.0),
            None => v.clone(),
        }),
        Passage::Cote => Some(json!(match entier(v)? {
            0 => "mouse",
            1 => "before",
            2 => "after",
            _ => return None,
        })),
        Passage::Suivi => match (v.as_bool(), entier(v)) {
            (Some(b), _) => Some(json!(b)),
            (_, Some(n @ 0..=1)) => Some(json!(n == 1)),
            _ => None,
        },
        Passage::Ecart => match v {
            Value::Object(cotes) => {
                let mut cotes = cotes.values().map(entier);
                let premier = cotes.next()??;
                cotes.all(|c| c == Some(premier)).then(|| json!(premier))
            }
            _ => entier(v).map(|n| json!(n)),
        },
        Passage::Couleur => couleur(v, true).map(|c| json!(c)),
        Passage::CouleurOuRien => couleur(v, true).map(|c| json!(c)),
        Passage::Degrade => {
            let couleurs = match v.get("colors") {
                Some(c) => c.as_array()?.iter().map(|c| couleur(c, false)).collect(),
                None => couleur(v, false).map(|c| vec![c]),
            }?;
            Some(match couleurs.as_slice() {
                [seule] => json!(seule),
                _ => json!({ "colors": couleurs, "angle": v.get("angle").unwrap_or(&json!(0)) }),
            })
        }
        Passage::Decalage => {
            let deux: Vec<i64> = match v {
                Value::String(s) => s.split([' ', ',']).flat_map(str::parse).collect(),
                Value::Array(l) => l.iter().filter_map(entier).collect(),
                Value::Object(o) => ["x", "y"]
                    .iter()
                    .filter_map(|c| entier(o.get(*c)?))
                    .collect(),
                _ => vec![entier(v)?, 0],
            };
            (deux.len() == 2).then(|| json!(deux))
        }
    }
}

/// Une courbe d'animation telle que Kinesis l'écrit.
fn courbe(v: &Value) -> Option<Value> {
    if v["type"] == "spring" {
        let frein = v.get("damping").or_else(|| v.get("dampening"))?;
        let (raideur, masse) = (v.get("stiffness")?, v.get("mass")?);
        return Some(json!({"spring": {"stiffness": raideur, "dampening": frein, "mass": masse}}));
    }
    v.get("points").map(|p| json!({ "bezier": p }))
}

impl Traduction {
    fn poser(&mut self, sorte: &str, nom: impl Into<String>, v: Value) {
        self.declarations.insert((sorte.into(), nom.into()), v);
    }

    fn option(&mut self, nom: &str, v: &Value) {
        if SANS_OBJET.iter().any(|s| nom.starts_with(s)) {
            return;
        }
        let connu = reglage(nom);
        // -1 : la couleur d'un autre réglage, ce que Kinesis fait sans rien dire.
        if matches!(connu, Some((_, Passage::CouleurOuRien))) && v.as_i64() == Some(-1) {
            return;
        }
        match connu.and_then(|(r, p)| Some((r, valeur(r, p, v)?))) {
            Some((r, v)) => self.poser("setting", r, v),
            None if connu.is_none() && eteint(v) => {}
            None if connu.is_some() => self.impossibles.push(format!("{nom} = {v}")),
            None => self.sans_effet.push(nom.to_string()),
        }
    }

    /// Une règle, un geste… : son rang dans le groupe lui sert de nom.
    fn rang(&mut self, groupe: &str, sorte: &str, v: Value) {
        let debut = format!("{groupe}/");
        let deja = |(s, n): &&Cle| s == sorte && n.starts_with(&debut);
        let n = self.declarations.keys().filter(deja).count();
        self.poser(sorte, format!("{debut}{n:03}"), v);
    }

    fn appel(&mut self, groupe: &str, fonction: &str, arguments: &[Value]) {
        let rien = Value::Null;
        let argument = |i: usize| arguments.get(i).unwrap_or(&rien);
        let texte = |v: &Value, champ: &str| v[champ].as_str().unwrap_or_default().to_string();
        let sans = |champ: &str| {
            let mut m = argument(0).as_object().cloned().unwrap_or_default();
            m.remove(champ);
            Value::Object(m)
        };
        match fonction {
            "config" => {
                let mut options = Vec::new();
                crate::hyprsrc::flatten(argument(0), "", &mut options);
                for (nom, v) in options {
                    self.option(&nom, &v);
                }
            }
            "env" => match (argument(0).as_str(), argument(1)) {
                (Some(nom), v) if v.is_string() || v.is_number() => {
                    self.poser("env", nom, v.clone());
                }
                _ => self.sans_effet.push("hl.env".into()),
            },
            "curve" => match (argument(0).as_str(), courbe(argument(1))) {
                (Some(nom), Some(c)) => {
                    self.poser("setting", format!("animations.curves.{nom}"), c);
                }
                _ => self.sans_effet.push("hl.curve".into()),
            },
            "animation" => {
                let a = argument(0);
                let mut feuille = Map::new();
                for (de, vers) in [
                    ("enabled", "enabled"),
                    ("speed", "speed"),
                    ("spring", "curve"),
                    ("bezier", "curve"),
                    ("style", "style"),
                ] {
                    if let Some(v) = a.get(de).filter(|v| !v.is_null()) {
                        feuille.insert(vers.into(), v.clone());
                    }
                }
                let nom = format!("animations.leaves.{}", texte(a, "leaf"));
                self.poser("setting", nom, Value::Object(feuille));
            }
            // Le nom d'une règle est celui de sa déclaration.
            "window_rule" | "layer_rule" => self.rang(groupe, fonction, sans("name")),
            "workspace_rule" => self.rang(groupe, fonction, argument(0).clone()),
            "device" => self.poser("device", texte(argument(0), "name"), sans("name")),
            "monitor" => self.poser("monitor", texte(argument(0), "output"), sans("output")),
            "bind" => match (argument(0).as_str(), raccourcis::action(argument(1))) {
                (Some(touches), Some(action)) => {
                    let mut v = json!({ "action": action });
                    if argument(2).is_object() {
                        v["options"] = argument(2).clone();
                    }
                    self.poser("bind", touches, v);
                }
                _ => self.sans_effet.push("hl.bind".into()),
            },
            // Une fonction Lua ne se range pas dans la base.
            "gesture" if argument(0)["action"] != crate::hyprsrc::FONCTION => {
                self.rang(groupe, fonction, argument(0).clone());
            }
            _ => self.sans_effet.push(format!("hl.{fonction}")),
        }
    }
}

/// Traduit le Lua d'un groupe. Une erreur de Lua arrête tout : mieux vaut
/// garder ce qui est en place que d'oublier la moitié d'un groupe.
pub fn du_lua(groupe: &str, lua: &str) -> Result<Traduction, String> {
    let source = crate::hyprsrc::evaluate_text(lua, Path::new(groupe));
    if let Some(e) = source.error {
        return Err(e);
    }
    let mut t = Traduction::default();
    for appel in &source.calls {
        t.appel(groupe, &appel.func, &appel.args);
    }
    t.sans_effet.sort();
    t.sans_effet.dedup();
    Ok(t)
}

/// Le groupe que tient ce fichier de Hyprland, quand le compositeur garde ses
/// réglages dans sa base.
fn groupe(chemin: &Path) -> Option<&'static str> {
    if !crate::compositeur::actuel().reglages_en_base()
        || chemin.parent()? != crate::compositeur::bureau::dossier_config()
        || chemin.extension()? != "lua"
    {
        return None;
    }
    let nom = chemin.file_stem()?.to_str()?;
    GROUPES.iter().find(|g| **g == nom).copied()
}

/// Les réglages du compositeur vont dans sa base, et non dans des fichiers.
pub fn ici() -> bool {
    crate::compositeur::actuel().reglages_en_base()
}

/// Le compositeur sait faire ce que règle cette option de Hyprland. Une option
/// qu'il ne connaît pas n'a rien à faire sur une page.
pub fn reglable(option: &str) -> bool {
    !ici() || reglage(option).is_some()
}

/// Ce changement va dans la base du compositeur, et non dans un fichier.
pub fn en_base(c: &Change) -> bool {
    groupe(&c.path).is_some()
}

fn ouvrir() -> Result<Base, String> {
    Base::ouvrir().ok_or_else(|| crate::i18n::tr("Kinesis introuvable").to_string())
}

/// Range ces groupes dans la base au lieu d'écrire leurs fichiers.
pub fn ecrire(changements: &[&Change]) -> Result<usize, String> {
    let groupes: Vec<(&str, &str)> = changements
        .iter()
        .filter_map(|c| Some((groupe(&c.path)?, c.content.as_deref().unwrap_or_default())))
        .collect();
    let Some(premier) = changements.first() else {
        return Ok(0);
    };
    let bilan = ranger(&ouvrir()?, &groupes, &crate::history::motif(&premier.path))?;
    // D'un bureau d'avant : la base tient désormais ce qu'ils disaient.
    for c in changements {
        mettre_de_cote(&c.path);
    }
    Ok(bilan.changees)
}

/// Le fichier d'un bureau d'avant, que Kinesis ne lit plus.
fn mettre_de_cote(chemin: &Path) {
    if chemin.is_file() {
        crate::config::depot::mettre_de_cote(chemin);
    }
}

/// Range le groupe d'une page. Ce que Kinesis ne sait pas faire revient en
/// erreur : le reste est enregistré, et la page dit pourquoi ce choix-là ne
/// change rien.
pub fn poser(groupe: &str, lua: &str, fichier: &Path) -> Result<(), String> {
    let motif = crate::history::motif(fichier);
    let bilan = ranger(&ouvrir()?, &[(groupe, lua)], &motif)?;
    mettre_de_cote(fichier);
    match bilan.impossibles.as_slice() {
        [] => Ok(()),
        l => Err(crate::tr!(
            "enregistré, mais Kinesis ne sait pas encore faire : {l}",
            l = l.join(", ")
        )),
    }
}

/// Reprend les fichiers qu'un bureau d'avant écrivait et que lui seul
/// connaissait : écrans, clavier, démarrage, raccourcis. Les autres se
/// refont depuis les réglages. Rend les noms repris.
pub fn reprendre(config_path: &Path) -> Result<Vec<String>, String> {
    if !ici() {
        return Ok(Vec::new());
    }
    let dossier = config_path.parent().unwrap_or(Path::new("."));
    if !FICHIERS.iter().any(|f| dossier.join(f).is_file()) {
        return Ok(Vec::new());
    }
    reprendre_de(&ouvrir()?, dossier)
}

/// Dans l'ordre de [`reprendre_de`].
const FICHIERS: [&str; 4] = ["inputs.lua", "monitors.lua", "autostart.lua", "binds.lua"];

fn reprendre_de(base: &Base, dossier: &Path) -> Result<Vec<String>, String> {
    let motif = crate::i18n::tr("reprise des anciens fichiers");
    let mut repris = Vec::new();
    for f in FICHIERS {
        let chemin = dossier.join(f);
        let Ok(lua) = std::fs::read_to_string(&chemin) else {
            continue;
        };
        let registre = base.lire(DOMAINE).map_err(|e| e.to_string())?;
        let groupe = f.trim_end_matches(".lua");
        // Déjà réglé dans la base : elle a raison, le fichier est d'avant.
        if !registre.values.contains_key(groupe) {
            let fait = match f {
                "autostart.lua" => {
                    let lignes = crate::session_start::scan_ours(&lua).into_iter();
                    let lignes: Vec<_> = lignes.map(|i| (i.enabled, i.command)).collect();
                    ranger_demarrage(base, &lignes)
                }
                "binds.lua" => ranger_raccourcis(base, &lua, motif),
                _ => ranger(base, &[(groupe, &lua)], motif).map(|_| ()),
            };
            if let Err(e) = fait {
                let e = format!("{f} : {e}");
                // Refusé en partie : le reste est rangé, le fichier a servi.
                let registre = base.lire(DOMAINE).map_err(|e| e.to_string())?;
                if !registre.values.contains_key(groupe) {
                    return Err(e);
                }
                tracing::warn!("{e}");
            }
        }
        crate::config::depot::mettre_de_cote(&chemin);
        repris.push(f.to_string());
    }
    Ok(repris)
}

/// Une fois rangés, la page les modifie un par un : le groupe ne sert qu'à
/// savoir qu'ils ont été repris.
fn ranger_raccourcis(base: &Base, lua: &str, motif: &str) -> Result<(), String> {
    let en_place = en_place(base)?;
    let mut binds = du_lua("binds", lua)?.declarations;
    binds.retain(|cle, _| !en_place.contains_key(cle));
    let voulus = [("binds", binds)].into();
    envoyer(base, voulus, BTreeMap::new(), motif).map(|_| ())
}

/// Un réglage déclaré, du nom que Kinesis lui donne.
pub fn declare(nom: &str) -> Option<Value> {
    let c = Base::ouvrir()?.lire_configuration().ok()?;
    let d = |d: &Declaration| d.kind == "setting" && d.name == nom;
    c.declarations.into_iter().find(d)?.value
}

/// Tout ce qui est déclaré, dans la forme que relit `kinesis config apply`.
pub fn copie() -> Result<String, String> {
    let c = ouvrir()?.lire_configuration().map_err(|e| e.to_string())?;
    serde_json::to_string_pretty(&c.declarations).map_err(|e| e.to_string())
}

/// Le lot d'écrans que Kinesis reprendra si personne ne le confirme.
static ECRANS_EN_ATTENTE: std::sync::Mutex<Option<i64>> = std::sync::Mutex::new(None);

fn ecrans_en_attente() -> Option<i64> {
    ECRANS_EN_ATTENTE.lock().ok()?.take()
}

/// Applique une disposition à l'essai : sans [`garder_ecrans`], Kinesis la
/// reprend de lui-même, même si le bureau a disparu entre-temps.
pub fn essayer_ecrans(lua: &str) -> Result<(), String> {
    let base = ouvrir()?;
    // Il refuse un second essai sur les mêmes écrans : le premier est rendu.
    if let Some(lot) = ecrans_en_attente() {
        let _ = base.reprendre(lot);
    }
    let lot = essai_ecrans(&base, lua)?;
    if let Ok(mut attente) = ECRANS_EN_ATTENTE.lock() {
        *attente = lot;
    }
    Ok(())
}

fn essai_ecrans(base: &Base, lua: &str) -> Result<Option<i64>, String> {
    let dire = |e: Echec| e.to_string();
    let mut voulus = du_lua(ECRANS, lua)?.declarations;
    let en_place = en_place(base)?;
    let registre = base.lire(DOMAINE).map_err(dire)?;
    // Un écran débranché garde sa place pour son retour.
    for cle in registre.values.get(ECRANS).map(tenus).unwrap_or_default() {
        if let (false, Some(v)) = (voulus.contains_key(&cle), en_place.get(&cle)) {
            voulus.insert(cle, v.clone());
        }
    }
    let motif = crate::i18n::tr("Écrans");
    let mut lot = lot(&[(ECRANS, voulus)].into(), &en_place, &registre, motif);
    if lot.changes.is_empty() {
        return Ok(None);
    }
    lot.confirm_within = Some(ECRANS_SECONDES);
    let r = base.configurer(&lot).map_err(dire)?;
    Ok(r.confirm_within.map(|_| r.batch))
}

/// Garde la disposition à l'essai.
pub fn garder_ecrans() -> Result<(), String> {
    match ecrans_en_attente() {
        Some(lot) => ouvrir()?.confirmer(lot).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

/// Rend la disposition d'avant l'essai ; faux s'il n'y en avait pas.
pub fn rendre_ecrans() -> Result<bool, String> {
    let Some(lot) = ecrans_en_attente() else {
        return Ok(false);
    };
    ouvrir()?.reprendre(lot).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Oublie toute disposition, écrans débranchés compris.
pub fn oublier_ecrans() -> Result<(), String> {
    ranger(&ouvrir()?, &[(ECRANS, "")], crate::i18n::tr("Écrans")).map(|_| ())
}

/// Les programmes lancés à l'ouverture de session : (actif, commande).
pub fn demarrage() -> Vec<(bool, String)> {
    let lus = Base::ouvrir().and_then(|b| b.lire(DOMAINE).ok());
    let liste = lus.and_then(|mut d| d.values.remove(DEMARRAGE_LISTE));
    liste.map(|v| lignes(&v)).unwrap_or_default()
}

fn lignes(v: &Value) -> Vec<(bool, String)> {
    let ligne = |l: &Value| Some((l[0].as_bool()?, l[1].as_str()?.to_string()));
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(ligne)
        .collect()
}

pub fn poser_demarrage(liste: &[(bool, String)]) -> Result<(), String> {
    ranger_demarrage(&ouvrir()?, liste)
}

fn ranger_demarrage(base: &Base, liste: &[(bool, String)]) -> Result<(), String> {
    let mut t = Traduction::default();
    for (_, commande) in liste.iter().filter(|(actif, _)| *actif) {
        t.rang(DEMARRAGE, "exec", json!(commande));
    }
    let notes = [(
        DEMARRAGE_LISTE.to_string(),
        (!liste.is_empty()).then(|| json!(liste)),
    )];
    let voulus = [(DEMARRAGE, t.declarations)].into();
    let motif = crate::i18n::tr("Démarrage automatique");
    envoyer(base, voulus, notes.into(), motif).map(|_| ())
}

/// Les noms qu'un groupe a déclarés, tels que [`DOMAINE`] les retient.
fn tenus(v: &Value) -> BTreeSet<Cle> {
    let paire = |v: &Value| Some((v[0].as_str()?.into(), v[1].as_str()?.into()));
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(paire)
        .collect()
}

/// Ce qu'un rangement a changé.
#[derive(Debug, Default, PartialEq)]
struct Bilan {
    changees: usize,
    impossibles: Vec<String>,
}

/// Met ces groupes en accord avec leur Lua, d'un seul lot.
fn ranger(base: &Base, groupes: &[(&str, &str)], motif: &str) -> Result<Bilan, String> {
    let mut voulus = BTreeMap::new();
    let mut impossibles = Vec::new();
    for (g, lua) in groupes {
        let t = du_lua(g, lua).map_err(|e| format!("{g} : {e}"))?;
        if !t.sans_effet.is_empty() {
            tracing::info!(
                "{}",
                crate::tr!(
                    "sans effet sur Kinesis ({g}) : {liste}",
                    g = g,
                    liste = t.sans_effet.join(", ")
                )
            );
        }
        impossibles.extend(t.impossibles);
        voulus.insert(*g, t.declarations);
    }
    Ok(Bilan {
        changees: envoyer(base, voulus, BTreeMap::new(), motif)?,
        impossibles,
    })
}

fn en_place(base: &Base) -> Result<BTreeMap<Cle, Value>, String> {
    let c = base.lire_configuration().map_err(|e| e.to_string())?;
    let paire = |d: Declaration| Some(((d.kind, d.name), d.value?));
    Ok(c.declarations.into_iter().filter_map(paire).collect())
}

/// Envoie ce qui a changé et rend le nombre de déclarations changées. Ce que
/// Kinesis refuse n'empêche pas le reste, et revient en erreur avec ses
/// raisons. `notes` : ce que [`DOMAINE`] retient en plus des noms.
fn envoyer(
    base: &Base,
    mut voulus: BTreeMap<&str, BTreeMap<Cle, Value>>,
    notes: BTreeMap<String, Option<Value>>,
    motif: &str,
) -> Result<usize, String> {
    let en_place = en_place(base)?;
    let registre = base.lire(DOMAINE).map_err(|e| e.to_string())?;
    let notes: BTreeMap<_, _> = notes
        .into_iter()
        .filter(|(nom, v)| registre.values.get(nom) != v.as_ref())
        .collect();
    let mut fautes: Vec<Faute> = Vec::new();
    loop {
        let mut lot = lot(&voulus, &en_place, &registre, motif);
        if !notes.is_empty() {
            let depot = lot.domains.entry(DOMAINE.into());
            let depot = depot.or_insert_with(|| depot_de(&registre));
            depot.values.extend(notes.clone());
        }
        let n = lot.changes.len();
        if n == 0 && lot.domains.is_empty() {
            break fini(0, &fautes);
        }
        match base.configurer(&lot) {
            Ok(r) => {
                r.remarks
                    .iter()
                    .for_each(|m| tracing::info!("Kinesis : {m}"));
                break fini(n, &fautes);
            }
            Err(Echec::Refus(dites)) => {
                let avant = fautes.len();
                let mut autres = Vec::new();
                for f in dites {
                    let cle = (f.kind.clone().unwrap_or_default(), f.name.clone());
                    match voulus.values_mut().any(|v| v.remove(&cle).is_some()) {
                        true => fautes.push(f),
                        false => autres.push(f),
                    }
                }
                // Rien à retirer : le même lot serait refusé sans fin.
                if fautes.len() == avant {
                    return Err(Echec::Refus(autres).to_string());
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn fini(n: usize, fautes: &[Faute]) -> Result<usize, String> {
    match fautes {
        [] => Ok(n),
        _ => Err(Echec::Refus(fautes.to_vec()).to_string()),
    }
}

/// Une écriture vide dans [`DOMAINE`], à la bonne version.
fn depot_de(registre: &crate::kinesis_db::Domaine) -> Depot {
    Depot {
        version: VERSION,
        from: (registre.version < VERSION).then_some(registre.version),
        values: BTreeMap::new(),
    }
}

/// Ce qui sépare la base de ce que veulent ces groupes.
fn lot(
    voulus: &BTreeMap<&str, BTreeMap<Cle, Value>>,
    en_place: &BTreeMap<Cle, Value>,
    registre: &crate::kinesis_db::Domaine,
    motif: &str,
) -> Lot {
    // Un nom voulu par deux groupes n'est oublié que si aucun ne le veut plus.
    let ailleurs: BTreeSet<Cle> = registre
        .values
        .iter()
        .filter(|(g, _)| !voulus.contains_key(g.as_str()))
        .flat_map(|(_, v)| tenus(v))
        .chain(voulus.values().flat_map(|v| v.keys().cloned()))
        .collect();
    let mut changements: BTreeMap<&Cle, Option<Value>> = BTreeMap::new();
    let mut noms: BTreeMap<String, Option<Value>> = BTreeMap::new();
    let avant: BTreeMap<&str, BTreeSet<Cle>> = voulus
        .keys()
        .map(|g| (*g, registre.values.get(*g).map(tenus).unwrap_or_default()))
        .collect();
    for (g, declarations) in voulus {
        for cle in avant[g].difference(&ailleurs) {
            if en_place.contains_key(cle) {
                changements.insert(cle, None);
            }
        }
        for (cle, v) in declarations {
            if en_place.get(cle) != Some(v) {
                changements.insert(cle, Some(v.clone()));
            } else {
                changements.remove(cle);
            }
        }
        if !avant[g].iter().eq(declarations.keys()) {
            let liste: Vec<Value> = declarations.keys().map(|(s, n)| json!([s, n])).collect();
            noms.insert(g.to_string(), (!liste.is_empty()).then(|| json!(liste)));
        }
    }
    let changes = changements
        .into_iter()
        .map(|((kind, name), value)| Declaration {
            kind: kind.clone(),
            name: name.clone(),
            value,
        })
        .collect();
    let mut domains = BTreeMap::new();
    if !noms.is_empty() {
        let depot = Depot {
            values: noms,
            ..depot_de(registre)
        };
        domains.insert(DOMAINE.to_string(), depot);
    }
    Lot {
        reason: motif.to_string(),
        changes,
        domains,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::kinesis_db::papier::Papier;
    use crate::tiling::OptValue;

    fn cle(sorte: &str, nom: &str) -> Cle {
        (sorte.into(), nom.into())
    }

    fn traduit(lua: &str) -> BTreeMap<Cle, Value> {
        let t = du_lua("g", lua).unwrap();
        assert_eq!(t.sans_effet, Vec::<String>::new(), "{lua}");
        t.declarations
    }

    /// Un seul réglage, posé par `hl.config`.
    fn option(chemin: &str, lua: &str) -> Option<(String, Value)> {
        let mut parts = chemin.rsplit('.');
        let feuille = format!("{} = {lua}", parts.next().unwrap());
        let table = parts.fold(feuille, |t, p| format!("{p} = {{ {t} }}"));
        let mut t = du_lua("g", &format!("hl.config({{ {table} }})")).unwrap();
        t.declarations.pop_first().map(|((_, n), v)| (n, v))
    }

    #[test]
    fn la_table_se_lit_en_entier() {
        let table = include_str!("declarations/reglages.txt");
        let mut vus = BTreeSet::new();
        for l in table.lines() {
            let nom = l.split(' ').next().unwrap();
            let (reglage, _) = reglage(nom).expect(l);
            assert!(
                vus.insert(reglage),
                "{reglage} : deux options pour un réglage"
            );
        }
        assert!(vus.len() > 140);
    }

    #[test]
    fn chaque_option_prend_la_forme_de_kinesis() {
        let voulu = |n: &str, v: Value| Some((n.to_string(), v));
        for (chemin, lua, attendu) in [
            (
                "general.border_size",
                "2",
                voulu("windows.border", json!(2)),
            ),
            ("general.gaps_in", "5.4", voulu("windows.gaps_in", json!(5))),
            // L'écran que le Panorama donne au tactile.
            (
                "input.touchdevice.output",
                "\"HDMI-A-2\"",
                voulu("touchscreen.output", json!("HDMI-A-2")),
            ),
            (
                "general.gaps_out",
                "{ top = 8, right = 8, bottom = 8, left = 8 }",
                voulu("windows.gaps_out", json!(8)),
            ),
            (
                "general.gaps_out",
                "{ top = 8, right = 0, bottom = 8, left = 8 }",
                None,
            ),
            (
                "general.col.active_border",
                "{ colors = { \"rgba(112233ff)\", \"rgba(445566aa)\" }, angle = 45 }",
                voulu(
                    "windows.active",
                    json!({"colors": ["#112233", "#445566aa"], "angle": 45}),
                ),
            ),
            (
                "general.col.inactive_border",
                "{ colors = { \"rgba(11223344)\" }, angle = 0 }",
                voulu("windows.inactive", json!("#11223344")),
            ),
            (
                "decoration.shadow.color",
                "\"rgba(1a1a1aff)\"",
                voulu("decoration.shadow.color", json!("#1a1a1aff")),
            ),
            (
                "decoration.shadow.offset",
                "\"2 -3\"",
                voulu("decoration.shadow.offset", json!([2, -3])),
            ),
            (
                "animations.enabled",
                "1",
                voulu("animations.enabled", json!(true)),
            ),
            (
                "input.follow_mouse",
                "1",
                voulu("mouse.follow", json!(true)),
            ),
            ("input.follow_mouse", "2", None),
            (
                "dwindle.force_split",
                "2",
                voulu("dwindle.side", json!("after")),
            ),
            (
                "general.layout",
                "\"master\"",
                voulu("windows.layout", json!("master")),
            ),
            (
                "general.layout",
                "\"monocle\"",
                voulu("windows.layout", json!("monocle")),
            ),
            ("general.layout", "\"lua:hyprdesk-x\"", None),
            ("group.groupbar.text_color_inactive", "-1", None),
            // Sans objet, ou déjà éteint : rien à dire.
            ("misc.disable_hyprland_logo", "true", None),
            ("decoration.dim_inactive", "false", None),
        ] {
            assert_eq!(option(chemin, lua), attendu, "{chemin} = {lua}");
        }
    }

    #[test]
    fn ce_que_kinesis_ne_fait_pas_est_dit() {
        let t = du_lua(
            "system",
            "hl.config({ misc = { vfr = true }, decoration = { dim_inactive = true } })\n\
             hl.permission(\"/usr/bin/grim\", \"screencopy\", \"allow\")\n\
             hl.gesture({ fingers = 3, direction = \"up\", action = function() end })\n\
             hl.config({ misc = { disable_splash_rendering = true, vrr = 0 } })",
        )
        .unwrap();
        assert_eq!(
            t.sans_effet,
            [
                "decoration.dim_inactive",
                "hl.gesture",
                "hl.permission",
                "misc.vfr"
            ]
        );
        assert_eq!(
            t.declarations,
            [(cle("setting", "display.vrr"), json!(0))].into()
        );
        assert!(du_lua("g", "hl.config({").is_err());
    }

    #[test]
    fn regles_courbes_et_variables() {
        let t = traduit(
            "hl.window_rule({ name = \"f\", match = { class = \"^(x)$\" }, float = true })\n\
             hl.window_rule({ match = { title = \"y\" }, opacity = 0.9 })\n\
             hl.workspace_rule({ workspace = \"3\", layout = \"master\" })\n\
             hl.device({ name = \"souris\", sensitivity = -0.5 })\n\
             hl.env(\"XCURSOR_SIZE\", \"24\")\n\
             hl.curve(\"douce\", { type = \"bezier\", points = { {0.1, 0.2}, {0.3, 1} } })\n\
             hl.curve(\"ressort\", { type = \"spring\", mass = 1, stiffness = 70, damping = 10 })\n\
             hl.animation({ leaf = \"windows\", enabled = true, speed = 4, bezier = \"douce\", style = \"popin 80%\" })\n\
             hl.animation({ leaf = \"fade\", enabled = false })",
        );
        let attendu: BTreeMap<Cle, Value> = [
            (
                cle("window_rule", "g/000"),
                json!({"match": {"class": "^(x)$"}, "float": true}),
            ),
            (
                cle("window_rule", "g/001"),
                json!({"match": {"title": "y"}, "opacity": 0.9}),
            ),
            (
                cle("workspace_rule", "g/000"),
                json!({"workspace": "3", "layout": "master"}),
            ),
            (cle("device", "souris"), json!({"sensitivity": -0.5})),
            (cle("env", "XCURSOR_SIZE"), json!("24")),
            (
                cle("setting", "animations.curves.douce"),
                json!({"bezier": [[0.1, 0.2], [0.3, 1]]}),
            ),
            (
                cle("setting", "animations.curves.ressort"),
                json!({"spring": {"stiffness": 70, "dampening": 10, "mass": 1}}),
            ),
            (
                cle("setting", "animations.leaves.windows"),
                json!({"enabled": true, "speed": 4, "curve": "douce", "style": "popin 80%"}),
            ),
            (
                cle("setting", "animations.leaves.fade"),
                json!({"enabled": false}),
            ),
        ]
        .into();
        assert_eq!(t, attendu);
    }

    /// Ce que les pages produisent vraiment se traduit sans erreur de Lua.
    #[test]
    fn les_fichiers_du_bureau_se_traduisent() {
        let mut cfg = Config::default();
        let h = &mut cfg.general.hypr;
        h.options
            .insert("general.border_size".into(), OptValue::Num(3.0));
        h.options
            .insert("input.sensitivity".into(), OptValue::Num(0.25));
        h.theme_borders = true;
        cfg.general.reduced_motion = true;
        let mut tout = BTreeMap::new();
        for (module, lua) in crate::genfiles::render(&cfg) {
            assert!(GROUPES.contains(&module), "{module}");
            tout.extend(du_lua(module, &lua).expect(module).declarations);
        }
        let entrees = crate::genfiles::inputs_block(&cfg);
        tout.extend(du_lua("e", &entrees).unwrap().declarations);
        assert_eq!(tout[&cle("setting", "windows.border")], json!(3));
        assert_eq!(tout[&cle("setting", "mouse.sensitivity")], json!(0.25));
        assert_eq!(
            tout[&cle("setting", "animations.leaves.windows")]["enabled"],
            json!(false)
        );
        assert!(tout[&cle("setting", "windows.active")]["colors"].is_array());
        assert!(tout.contains_key(&cle("env", "XDG_CURRENT_DESKTOP")));
    }

    fn changees(b: &Base, groupes: &[(&str, &str)], motif: &str) -> usize {
        ranger(b, groupes, motif).unwrap().changees
    }

    fn noms(k: &Papier) -> Vec<(String, Value)> {
        let t = k.tenu.lock().unwrap();
        let mut v: Vec<_> = t
            .declarations
            .iter()
            .map(|d| (format!("{} {}", d.kind, d.name), d.value.clone().unwrap()))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    fn lots(k: &Papier) -> usize {
        let t = k.tenu.lock().unwrap();
        t.recues
            .iter()
            .filter(|r| r.get("configure").is_some())
            .count()
    }

    #[test]
    fn un_groupe_n_oublie_que_ce_qu_il_a_declare() {
        let k = Papier::lancer("groupes");
        let b = k.base();
        // Déclaré par un autre programme : jamais touché.
        k.tenu.lock().unwrap().declarations.push(Declaration {
            kind: "setting".into(),
            name: "space.gap".into(),
            value: Some(json!(80)),
        });
        let regles = "hl.window_rule({ match = { class = \"a\" }, float = true })\n\
                      hl.window_rule({ match = { class = \"b\" }, float = true })";
        let env = "hl.env(\"A\", \"1\")";
        assert_eq!(changees(&b, &[("rules", regles), ("env", env)], "essai"), 3);
        assert_eq!(noms(&k).len(), 4);
        // Déjà ainsi : aucun lot.
        assert_eq!(changees(&b, &[("rules", regles), ("env", env)], "essai"), 0);
        assert_eq!(lots(&k), 1);
        // Une règle de moins ; l'autre groupe n'est pas concerné.
        let moins = "hl.window_rule({ match = { class = \"b\" }, float = true })";
        assert_eq!(changees(&b, &[("rules", moins)], "essai"), 2);
        assert_eq!(
            noms(&k),
            [
                ("env A".to_string(), json!("1")),
                ("setting space.gap".into(), json!(80)),
                (
                    "window_rule rules/000".into(),
                    json!({"match": {"class": "b"}, "float": true})
                ),
            ]
        );
        // Plus rien : le groupe quitte aussi le registre.
        ranger(&b, &[("rules", ""), ("env", "")], "essai").unwrap();
        assert_eq!(noms(&k), [("setting space.gap".to_string(), json!(80))]);
        assert!(b.lire(DOMAINE).unwrap().values.is_empty());
    }

    #[test]
    fn deux_groupes_pour_un_meme_nom() {
        let k = Papier::lancer("partage");
        let b = k.base();
        let a = "hl.env(\"A\", \"1\")";
        ranger(&b, &[("env", a), ("system", a)], "essai").unwrap();
        assert_eq!(changees(&b, &[("env", "")], "essai"), 0);
        assert_eq!(noms(&k), [("env A".to_string(), json!("1"))]);
        ranger(&b, &[("system", "")], "essai").unwrap();
        assert!(noms(&k).is_empty());
    }

    #[test]
    fn un_refus_n_empeche_pas_le_reste() {
        let k = Papier::lancer("refus");
        let b = k.base();
        let raison = "300 ne convient pas";
        k.tenu
            .lock()
            .unwrap()
            .fautes
            .insert("windows.border".into(), raison.into());
        let lua = "hl.config({ general = { border_size = 300, gaps_in = 4 } })";
        let e = ranger(&b, &[("appearance", lua)], "essai").unwrap_err();
        assert!(e.contains(raison) && e.contains("windows.border"), "{e}");
        assert_eq!(
            noms(&k),
            [("setting windows.gaps_in".to_string(), json!(4))]
        );
        // Le registre ne retient que ce qui est vraiment déclaré.
        assert_eq!(
            b.lire(DOMAINE).unwrap().values["appearance"],
            json!([["setting", "windows.gaps_in"]])
        );
        // Un domaine refusé arrête tout.
        k.tenu.lock().unwrap().refus = Some("non".into());
        assert!(ranger(&b, &[("env", "hl.env(\"B\", \"1\")")], "essai").is_err());
    }

    #[test]
    fn des_ecrans_a_l_essai() {
        let k = Papier::lancer("ecrans");
        let b = k.base();
        let deux = "hl.monitor({ output = \"DP-1\", mode = \"1920x1080@60\", scale = 1 })\n\
                    hl.monitor({ output = \"DP-2\", mode = \"1280x720@60\", scale = 1 })";
        assert!(essai_ecrans(&b, deux).unwrap().is_some());
        // DP-2 débranché : sa place reste, seul DP-1 change.
        let un = "hl.monitor({ output = \"DP-1\", disabled = true })";
        assert!(essai_ecrans(&b, un).unwrap().is_some());
        assert_eq!(
            noms(&k),
            [
                ("monitor DP-1".to_string(), json!({"disabled": true})),
                (
                    "monitor DP-2".into(),
                    json!({"mode": "1280x720@60", "scale": 1})
                ),
            ]
        );
        assert_eq!(essai_ecrans(&b, un), Ok(None), "déjà ainsi");
        let t = k.tenu.lock().unwrap();
        let delais: Vec<_> = t
            .recues
            .iter()
            .filter_map(|r| r.get("configure")?.get("confirm_within"))
            .collect();
        assert_eq!(delais, [&json!(20), &json!(20)]);
    }

    #[test]
    fn le_demarrage_garde_ses_lignes_coupees() {
        let k = Papier::lancer("demarrage");
        let b = k.base();
        let liste = [
            (true, "a".to_string()),
            (false, "b".into()),
            (true, "c".into()),
        ];
        ranger_demarrage(&b, &liste).unwrap();
        assert_eq!(
            noms(&k),
            [
                ("exec autostart/000".to_string(), json!("a")),
                ("exec autostart/001".into(), json!("c")),
            ]
        );
        let relue = |b: &Base| lignes(&b.lire(DOMAINE).unwrap().values[DEMARRAGE_LISTE]);
        assert_eq!(relue(&b), liste);
        // Une ligne coupée seule change la liste, pas les déclarations.
        ranger_demarrage(&b, &[(true, "a".into()), (true, "c".into())]).unwrap();
        assert_eq!((noms(&k).len(), relue(&b).len()), (2, 2));
        ranger_demarrage(&b, &[]).unwrap();
        assert!(noms(&k).is_empty() && b.lire(DOMAINE).unwrap().values.is_empty());
    }

    #[test]
    fn les_fichiers_d_avant_entrent_dans_la_base() {
        let k = Papier::lancer("reprise");
        let b = k.base();
        let d = std::env::temp_dir().join(format!("hyprdesk-reprise-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ecrire = |f: &str, s: &str| std::fs::write(d.join(f), s).unwrap();
        ecrire(
            "inputs.lua",
            "hl.config({ input = { kb_layout = \"fr\" } })",
        );
        ecrire(
            "monitors.lua",
            "hl.monitor({ output = \"DP-1\", mode = \"1920x1080@60\", scale = 1 })",
        );
        let demarrage = [(true, "a".to_string()), (false, "b".into())];
        ecrire("autostart.lua", &crate::session_start::render(&demarrage));
        ecrire(
            "binds.lua",
            "local m = \"SUPER\"\nhl.bind(m .. \" + T\", hl.dsp.exec_cmd(\"kitty\"))\n\
             hl.bind(m .. \" + Q\", hl.dsp.window.close(), { locked = true })",
        );
        assert_eq!(reprendre_de(&b, &d).unwrap(), FICHIERS);
        assert_eq!(
            noms(&k),
            [
                (
                    "bind SUPER + Q".to_string(),
                    json!({"action": "hl.dsp.window.close", "options": {"locked": true}})
                ),
                (
                    "bind SUPER + T".into(),
                    json!({"action": {"hl.dsp.exec_cmd": "kitty"}})
                ),
                ("exec autostart/000".into(), json!("a")),
                (
                    "monitor DP-1".into(),
                    json!({"mode": "1920x1080@60", "scale": 1})
                ),
                ("setting keyboard.layout".into(), json!("fr")),
            ]
        );
        assert!(d.join("binds.lua.avant-kinesis-db").is_file());
        assert_eq!(reprendre_de(&b, &d).unwrap(), Vec::<String>::new());
        // Revenu d'une sauvegarde, un vieux fichier ne reprend pas la main.
        ecrire(
            "inputs.lua",
            "hl.config({ input = { kb_layout = \"us\" } })",
        );
        reprendre_de(&b, &d).unwrap();
        assert!(noms(&k).contains(&("setting keyboard.layout".into(), json!("fr"))));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Contre un Kinesis en marche, dans une session d'essai jetable :
    /// `KINESIS_ECRAN=<sortie>` et `--ignored`.
    #[test]
    #[ignore = "demande un Kinesis d'essai en marche"]
    fn kinesis_en_marche() {
        let ecran = std::env::var("KINESIS_ECRAN").unwrap();
        let lua = |echelle: &str| {
            format!(
                "hl.monitor({{ output = \"{ecran}\", mode = \"1600x900@60\", \
                 position = \"0x0\", scale = {echelle}, transform = 0, vrr = 0 }})"
            )
        };
        let tenu = || {
            let cle = cle("monitor", &ecran);
            en_place(&ouvrir().unwrap()).unwrap().remove(&cle)
        };
        assert!(ici());
        // Rendu à la demande.
        essayer_ecrans(&lua("2")).unwrap();
        assert_eq!(tenu().unwrap()["scale"], json!(2));
        assert_eq!(rendre_ecrans(), Ok(true));
        assert_eq!((tenu(), rendre_ecrans()), (None, Ok(false)));
        // Deux essais de suite, puis gardé.
        essayer_ecrans(&lua("2")).unwrap();
        essayer_ecrans(&lua("1.25")).unwrap();
        garder_ecrans().unwrap();
        assert_eq!(tenu().unwrap()["scale"], json!(1.25));
        // Oublié sans confirmation : Kinesis le reprend seul.
        essayer_ecrans(&lua("2")).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(ECRANS_SECONDES as u64 + 2));
        assert_eq!(tenu().unwrap()["scale"], json!(1.25));
        let demarrage = [
            (true, "touch /tmp/lance".to_string()),
            (false, "touch /tmp/coupe".into()),
        ];
        poser_demarrage(&demarrage).unwrap();
        assert_eq!(super::demarrage(), demarrage);
        // Un raccourci d'origine, coupé puis rétabli.
        let combo = crate::hypr::parse_combo("ALT + Q").unwrap();
        let pose = || {
            let binds = hyprpanel_core::ipc::query_json("binds").unwrap();
            let binds = binds.as_array().unwrap().clone();
            binds
                .iter()
                .filter(|b| b["modmask"] == 8 && b["key"] == "Q")
                .count()
        };
        use crate::binds_file::Edit;
        assert_eq!(pose(), 1);
        let fait = raccourcis::edit(&combo, &Edit::Disable).unwrap();
        assert_eq!((pose(), raccourcis::disabled().len()), (0, 1));
        raccourcis::undo(&fait).unwrap();
        assert_eq!((pose(), raccourcis::disabled().len()), (1, 0));
    }

    /// Sur Hyprland, tout reste en fichiers.
    #[test]
    fn hyprland_garde_ses_fichiers() {
        let p = crate::compositeur::bureau::dossier_config().join("rules.lua");
        if crate::compositeur::actuel() == crate::compositeur::Compositeur::Hyprland {
            assert_eq!(groupe(&p), None);
        }
    }
}
