//! Les raccourcis du compositeur, déclarés dans `kinesis.db`.
//!
//! Sur Hyprland, la page Raccourcis modifie `binds.lua`. Ici, chaque raccourci
//! est une déclaration `bind` nommée par ses touches, et `"action": null` coupe
//! celui que Kinesis pose de lui-même sur ces touches. Ce qui est coupé garde
//! sa valeur dans le domaine du bureau ([`COUPES`]), pour être rétabli.
//!
//! Kinesis ne dit pas les arguments de ses raccourcis d'origine : on peut les
//! couper et les rétablir, pas les déplacer.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{DOMAINE, depot_de, ouvrir};
use crate::binds_file::{Disabled, Edit, Edited, same_combo};
use crate::keymap::{SourceBind, call_key};
use crate::kinesis_db::{Base, Declaration, Domaine, Lot};

/// Ce que la page montre comme fichier d'un raccourci déclaré.
pub const FICHIER: &str = "kinesis.db";
/// Un raccourci que Kinesis pose de lui-même.
pub const ORIGINE: &str = "Kinesis";
/// Les raccourcis coupés : nom, ce qu'il fait, et sa déclaration s'il en a une.
const COUPES: &str = "binds.off";

type Combo = (u32, String);

/// Le nom que Kinesis donne à la touche d'un de ses raccourcis. Lui distingue
/// `q` de `Q` : coupé sous l'autre nom, le raccourci resterait.
fn nom_d_origine(binds: &Value, combo: &Combo) -> Option<String> {
    let touche = |b: &Value| match b["key"].as_str() {
        Some(k) if !k.is_empty() => Some(k.to_string()),
        _ => crate::hypr::bind_key(b),
    };
    binds.as_array()?.iter().find_map(|b| {
        let la = (b["modmask"].as_u64()? as u32, crate::hypr::bind_key(b)?);
        same_combo(&la, combo).then(|| Some(nom(&(la.0, touche(b)?))))?
    })
}

/// Le nom d'une déclaration : ses touches, comme Hyprland les écrit.
fn nom((masque, touche): &Combo) -> String {
    match crate::hypr::modmask_name(u64::from(*masque)) {
        m if m.is_empty() => touche.clone(),
        m => format!("{m} + {touche}"),
    }
}

fn combo(nom: &str, valeur: &Value) -> Option<Combo> {
    crate::hypr::parse_combo(valeur["keys"].as_str().unwrap_or(nom))
}

/// L'appel `hl.dsp.…` d'une déclaration, comme il s'écrirait en Lua.
fn appel(action: &Value) -> Option<String> {
    let (fonction, arguments) = match action {
        Value::String(f) => (f, Vec::new()),
        Value::Object(o) => {
            let (f, a) = o.iter().next()?;
            let a = match a {
                Value::Array(l) => l.iter().collect(),
                seul => vec![seul],
            };
            (f, a)
        }
        _ => return None,
    };
    let arguments: Vec<String> = arguments
        .into_iter()
        .map(crate::hyprset::json_lua)
        .collect();
    Some(call_key(&format!("{fonction}({})", arguments.join(", "))))
}

/// L'action d'une déclaration, d'après un appel relevé par `hyprsrc`.
pub(super) fn action(releve: &Value) -> Option<Value> {
    let fonction = format!("hl.dsp.{}", releve["__dsp"].as_str()?);
    Some(
        match crate::binds_file::packed(&releve["args"]).as_slice() {
            [] => json!(fonction),
            [seul] if !seul.is_array() => json!({ fonction: seul }),
            plusieurs => json!({ fonction: plusieurs }),
        },
    )
}

/// Ce que fait un raccourci : la commande lancée, sinon l'appel.
fn quoi(action: &Value) -> String {
    match action["hl.dsp.exec_cmd"].as_str() {
        Some(commande) => commande.to_string(),
        None => appel(action).unwrap_or_default(),
    }
}

/// Ce que fait un raccourci d'origine, d'après la fonction que Kinesis nomme
/// (sans ses arguments) ; une fonction nouvelle garde son nom.
pub fn quoi_d_origine(fonction: &str) -> &str {
    match fonction {
        "anchor" => "Ancrer la fenêtre",
        "atlas" => "Montrer tout l'espace",
        "center" => "Centrer la fenêtre",
        "close" => "Fermer la fenêtre",
        "drag" => "Déplacer la fenêtre à la souris",
        "exec_cmd" => "Lancer un programme",
        "float" => "Fenêtre flottante",
        "focus" => "Aller à une fenêtre ou à un workspace",
        "fullscreen" => "Plein écran",
        "go" => "Aller à une place enregistrée",
        "layout" => "Changer la disposition",
        "move" => "Déplacer la fenêtre",
        "pan" => "Se déplacer dans l'espace",
        "pin" => "Épingler la fenêtre",
        "release_pointer" => "Libérer le pointeur",
        "resize" => "Redimensionner la fenêtre",
        "save" => "Enregistrer cette place",
        "scale" => "Changer l'échelle",
        "sleep" => "Endormir la fenêtre",
        "wake" => "Réveiller la fenêtre",
        "zoom_in" => "Agrandir",
        "zoom_out" => "Réduire",
        autre => autre,
    }
}

/// Les raccourcis déclarés, coupés compris.
fn declares(base: &Base) -> Result<Vec<Declaration>, String> {
    let c = base.lire_configuration().map_err(|e| e.to_string())?;
    let bind = |d: &Declaration| d.kind == "bind" && d.value.is_some();
    Ok(c.declarations.into_iter().filter(bind).collect())
}

/// Les raccourcis du compositeur, d'où qu'ils viennent.
pub fn sources() -> Vec<SourceBind> {
    let binds = hyprpanel_core::ipc::query_json("binds").unwrap_or_default();
    let declares = Base::ouvrir().and_then(|b| declares(&b).ok());
    sources_de(&declares.unwrap_or_default(), &binds)
}

fn sources_de(declares: &[Declaration], binds: &Value) -> Vec<SourceBind> {
    let declare = |(i, d): (usize, &Declaration)| {
        let v = d.value.as_ref()?;
        Some(SourceBind {
            combo: combo(&d.name, v)?,
            line: i + 1,
            action: quoi(&v["action"]),
            call: appel(&v["action"])?,
            file: FICHIER.into(),
        })
    };
    let mut out: Vec<SourceBind> = declares.iter().enumerate().filter_map(declare).collect();
    for b in binds.as_array().into_iter().flatten() {
        let du_bureau = b["description"]
            .as_str()
            .is_some_and(|d| d.starts_with("hyprdesk"));
        let ailleurs = b["submap"].as_str().is_some_and(|s| !s.is_empty());
        let (Some(masque), Some(touche)) = (b["modmask"].as_u64(), crate::hypr::bind_key(b)) else {
            continue;
        };
        let combo = (masque as u32, touche);
        if du_bureau || ailleurs || out.iter().any(|s| same_combo(&s.combo, &combo)) {
            continue;
        }
        let action = b["dispatcher"].as_str().unwrap_or_default();
        let action = action.trim_start_matches("HL.Dispatcher(");
        out.push(SourceBind {
            combo,
            line: 0,
            action: action.trim_end_matches(')').to_string(),
            call: String::new(),
            file: ORIGINE.into(),
        });
    }
    out
}

/// Un raccourci coupé, tel que le domaine du bureau le retient.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Coupe {
    name: String,
    what: String,
    /// `None` : un raccourci d'origine, qu'oublier la déclaration rétablit.
    value: Option<Value>,
}

impl Coupe {
    fn combo(&self) -> Option<Combo> {
        combo(&self.name, self.value.as_ref().unwrap_or(&Value::Null))
    }
}

fn coupes(d: &Domaine) -> Vec<Coupe> {
    let liste = d.values.get(COUPES).cloned().unwrap_or_default();
    serde_json::from_value(liste).unwrap_or_default()
}

pub fn disabled() -> Vec<Disabled> {
    let lus = Base::ouvrir().and_then(|b| b.lire(DOMAINE).ok());
    let ligne = |(i, c): (usize, Coupe)| {
        Some(Disabled {
            line: i + 1,
            combo: c.combo()?,
            what: c.what,
        })
    };
    let coupes = lus.map(|d| coupes(&d)).unwrap_or_default();
    coupes.into_iter().enumerate().filter_map(ligne).collect()
}

/// De quoi refaire un état : les déclarations d'un côté, les coupés de l'autre.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Etat {
    changes: Vec<Declaration>,
    off: Vec<Coupe>,
}

impl Etat {
    fn texte(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    fn lu(texte: &str) -> Result<Self, String> {
        serde_json::from_str(texte).map_err(|e| e.to_string())
    }

    /// Les changements de `autre` qui ne sont pas déjà ici.
    fn completer(&mut self, autre: Vec<Declaration>) {
        for d in autre {
            if !self.changes.iter().any(|c| c.name == d.name) {
                self.changes.push(d);
            }
        }
    }
}

/// Deux modifications de suite, annulées ensemble.
pub fn puis(premiere: Edited, seconde: Edited) -> Result<Edited, String> {
    let mut avant = Etat::lu(&premiere.before)?;
    avant.completer(Etat::lu(&seconde.before)?.changes);
    let mut apres = Etat::lu(&seconde.after)?;
    apres.completer(Etat::lu(&premiere.after)?.changes);
    Ok(Edited {
        before: avant.texte(),
        after: apres.texte(),
    })
}

pub fn edit(combo: &Combo, e: &Edit) -> Result<Edited, String> {
    let binds = hyprpanel_core::ipc::query_json("binds").unwrap_or_default();
    edit_sur(&ouvrir()?, &binds, combo, e)
}

fn edit_sur(base: &Base, binds: &Value, combo: &Combo, e: &Edit) -> Result<Edited, String> {
    let declares = declares(base)?;
    let registre = base.lire(DOMAINE).map_err(|e| e.to_string())?;
    let avant = coupes(&registre);
    let mut apres = avant.clone();
    let coupe = avant
        .iter()
        .position(|c| c.combo().is_some_and(|c| same_combo(&c, combo)));
    let actif = declares.iter().find(|d| {
        let v = d.value.as_ref().filter(|v| !v["action"].is_null());
        v.and_then(|v| self::combo(&d.name, v))
            .is_some_and(|c| same_combo(&c, combo))
    });
    let mut voulus: BTreeMap<String, Option<Value>> = BTreeMap::new();
    let introuvable = || crate::tr!("raccourci {c} introuvable", c = nom(combo));
    match (e, actif) {
        (Edit::Disable, _) => {
            let (name, value, what) = match actif {
                Some(d) => {
                    let v = d.value.clone().unwrap_or_default();
                    (d.name.clone(), Some(v.clone()), quoi(&v["action"]))
                }
                None => {
                    let sources = sources_de(&declares, binds);
                    let s = sources
                        .iter()
                        .find(|s| s.file == ORIGINE && same_combo(&s.combo, combo))
                        .ok_or_else(introuvable)?;
                    let name = nom_d_origine(binds, combo).unwrap_or_else(|| nom(combo));
                    let quoi = crate::i18n::tr(quoi_d_origine(&s.action));
                    (name, None, quoi.to_string())
                }
            };
            let mut rien = json!({ "action": null });
            if let Some(touches) = value.as_ref().and_then(|v| v.get("keys")) {
                rien["keys"] = touches.clone();
            }
            voulus.insert(name.clone(), Some(rien));
            apres.retain(|c| c.name != name);
            apres.push(Coupe { name, what, value });
        }
        (Edit::Enable, Some(d)) => {
            return Err(crate::tr!(
                "Ces touches servent maintenant à « {w} » : libérez-les d'abord.",
                w = quoi(&d.value.as_ref().unwrap_or(&Value::Null)["action"])
            ));
        }
        (Edit::Enable, None) => {
            let c = apres.remove(coupe.ok_or_else(introuvable)?);
            voulus.insert(c.name, c.value);
        }
        (Edit::Delete, Some(d)) => {
            voulus.insert(d.name.clone(), None);
        }
        (Edit::Delete, None) => {
            let i = coupe.ok_or_else(introuvable)?;
            if avant[i].value.is_none() {
                return Err(crate::i18n::tr(
                    "Ce raccourci est celui de Kinesis : il se coupe, il ne se supprime pas.",
                )
                .to_string());
            }
            voulus.insert(apres.remove(i).name, None);
        }
        (Edit::Rebind(touches), Some(d)) => {
            let nouveau = crate::hypr::parse_combo(touches)
                .ok_or_else(|| crate::tr!("combinaison « {c} » non comprise", c = touches))?;
            let mut v = d.value.clone().unwrap_or_default();
            if let Some(o) = v.as_object_mut() {
                o.remove("keys");
            }
            voulus.insert(d.name.clone(), None);
            // Un raccourci coupé sur ces touches laisse la place, sous son nom.
            let place = |d: &&Declaration| {
                let v = d.value.as_ref().filter(|v| v["action"].is_null());
                v.and_then(|v| self::combo(&d.name, v))
                    .is_some_and(|c| same_combo(&c, &nouveau))
            };
            let name = declares.iter().find(place).map_or(touches, |d| &d.name);
            voulus.insert(name.clone(), Some(v));
        }
        (Edit::Rebind(_), None) => {
            return Err(crate::i18n::tr(
                "Kinesis ne dit pas encore tout ce que fait ce raccourci : coupez-le, puis créez le vôtre.",
            )
            .to_string());
        }
        (Edit::Action(lua), _) => {
            let mut v = actif.and_then(|d| d.value.clone()).unwrap_or(json!({}));
            v["action"] = action_lua(lua)?;
            let origine = || nom_d_origine(binds, combo).unwrap_or_else(|| nom(combo));
            let name = actif.map_or_else(origine, |d| d.name.clone());
            voulus.insert(name, Some(v));
        }
    }
    let changes = |de: &dyn Fn(&str) -> Option<Value>| -> Vec<Declaration> {
        let declaration = |name: &String| Declaration {
            kind: "bind".into(),
            name: name.clone(),
            value: de(name),
        };
        voulus.keys().map(declaration).collect()
    };
    let en_place = |n: &str| declares.iter().find(|d| d.name == n)?.value.clone();
    let fait = Edited {
        before: Etat {
            changes: changes(&en_place),
            off: avant,
        }
        .texte(),
        after: Etat {
            changes: changes(&|n| voulus[n].clone()),
            off: apres,
        }
        .texte(),
    };
    poser(base, &registre, &fait.after)?;
    Ok(fait)
}

/// L'action écrite en Lua (`hl.dsp.exec_cmd("…")`), en déclaration.
fn action_lua(lua: &str) -> Result<Value, String> {
    let source = format!("hl.bind(\"X\", {lua})");
    let source = crate::hyprsrc::evaluate_text(&source, std::path::Path::new("binds"));
    let releve = source.calls.first().and_then(|c| action(c.args.get(1)?));
    releve.ok_or_else(|| source.error.unwrap_or_else(|| lua.to_string()))
}

fn poser(base: &Base, registre: &Domaine, etat: &str) -> Result<(), String> {
    let etat = Etat::lu(etat)?;
    let mut depot = depot_de(registre);
    if coupes(registre) != etat.off {
        let v = (!etat.off.is_empty()).then(|| json!(etat.off));
        depot.values.insert(COUPES.into(), v);
    }
    let mut lot = Lot {
        reason: crate::i18n::tr("Raccourcis").into(),
        changes: etat.changes,
        ..Default::default()
    };
    if !depot.values.is_empty() {
        lot.domains.insert(DOMAINE.into(), depot);
    }
    base.configurer(&lot).map(|_| ()).map_err(|e| e.to_string())
}

/// Annule une modification, si rien n'y a touché depuis.
pub fn undo(fait: &Edited) -> Result<(), String> {
    undo_sur(&ouvrir()?, fait)
}

fn undo_sur(base: &Base, fait: &Edited) -> Result<(), String> {
    let apres = Etat::lu(&fait.after)?;
    let declares = declares(base)?;
    let registre = base.lire(DOMAINE).map_err(|e| e.to_string())?;
    let la = |n: &str| declares.iter().find(|d| d.name == n)?.value.clone();
    if coupes(&registre) != apres.off || apres.changes.iter().any(|c| la(&c.name) != c.value) {
        return Err(
            crate::i18n::tr("Les raccourcis ont changé depuis : annulation impossible.")
                .to_string(),
        );
    }
    poser(base, &registre, &fait.before)
}

/// Rétablit tous les raccourcis coupés ; rend leur nombre.
pub fn enable_all() -> Result<usize, String> {
    let base = ouvrir()?;
    let registre = base.lire(DOMAINE).map_err(|e| e.to_string())?;
    let coupes = coupes(&registre);
    let n = coupes.len();
    let changes = coupes.into_iter().map(|c| Declaration {
        kind: "bind".into(),
        name: c.name,
        value: c.value,
    });
    let etat = Etat {
        changes: changes.collect(),
        off: Vec::new(),
    };
    if n > 0 {
        poser(&base, &registre, &etat.texte())?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinesis_db::papier::Papier;

    fn binds() -> Value {
        json!([
            {"modmask": 8, "key": "Q", "keycode": 0, "submap": "", "description": "",
             "dispatcher": "HL.Dispatcher(close)"},
            {"modmask": 8, "key": "", "keycode": 10, "submap": "", "description": "",
             "dispatcher": "HL.Dispatcher(focus)"},
            {"modmask": 64, "key": "space", "keycode": 0, "submap": "",
             "description": "hyprdesk : lanceur", "dispatcher": "HL.Dispatcher(exec_cmd)"},
        ])
    }

    fn c(s: &str) -> Combo {
        crate::hypr::parse_combo(s).unwrap()
    }

    fn avec(k: &Papier, nom: &str, v: Value) {
        k.tenu.lock().unwrap().declarations.push(Declaration {
            kind: "bind".into(),
            name: nom.into(),
            value: Some(v),
        });
    }

    fn en_base(k: &Papier) -> Vec<(String, Value)> {
        let t = k.tenu.lock().unwrap();
        let paire = |d: &Declaration| (d.name.clone(), d.value.clone().unwrap());
        let mut v: Vec<_> = t.declarations.iter().map(paire).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    #[test]
    fn d_ou_vient_chaque_raccourci() {
        let kitty = json!({"action": {"hl.dsp.exec_cmd": "kitty"}});
        let focus = json!({"keys": "SUPER + 1", "action": {"hl.dsp.focus": {"workspace": 1}}});
        let declares = [("SUPER + T", kitty), ("premier", focus)].map(|(n, v)| Declaration {
            kind: "bind".into(),
            name: n.into(),
            value: Some(v),
        });
        let s = sources_de(&declares, &binds());
        let vus: Vec<_> = s
            .iter()
            .map(|s| {
                (
                    nom(&s.combo),
                    s.file.as_str(),
                    s.action.as_str(),
                    s.call.as_str(),
                )
            })
            .collect();
        assert_eq!(
            vus,
            [
                ("SUPER + t".into(), FICHIER, "kitty", "exec_cmd(\"kitty\")"),
                (
                    "SUPER + 1".into(),
                    FICHIER,
                    "focus({workspace=1})",
                    "focus({workspace=1})"
                ),
                ("ALT + q".into(), ORIGINE, "close", ""),
                ("ALT + code:10".into(), ORIGINE, "focus", ""),
            ]
        );
    }

    #[test]
    fn un_raccourci_d_origine_se_coupe_et_revient() {
        let k = Papier::lancer("origine");
        let b = k.base();
        let fait = edit_sur(&b, &binds(), &c("ALT + Q"), &Edit::Disable).unwrap();
        assert_eq!(
            en_base(&k),
            [("ALT + Q".to_string(), json!({"action": null}))]
        );
        let off = |b: &Base| coupes(&b.lire(DOMAINE).unwrap());
        assert_eq!(off(&b)[0].what, crate::i18n::tr("Fermer la fenêtre"));
        // Ni déplacé, ni supprimé.
        for e in [Edit::Delete, Edit::Rebind("ALT + W".into())] {
            assert!(edit_sur(&b, &binds(), &c("ALT + Q"), &e).is_err());
        }
        edit_sur(&b, &binds(), &c("ALT + Q"), &Edit::Enable).unwrap();
        assert!(en_base(&k).is_empty() && off(&b).is_empty());
        // La modification annulée n'est plus celle en place.
        assert!(undo_sur(&b, &fait).is_err());
        let fait = edit_sur(&b, &binds(), &c("ALT + Q"), &Edit::Disable).unwrap();
        undo_sur(&b, &fait).unwrap();
        assert!(en_base(&k).is_empty() && off(&b).is_empty());
    }

    #[test]
    fn un_raccourci_declare_se_deplace_se_coupe_se_supprime() {
        let k = Papier::lancer("declare");
        let b = k.base();
        let kitty = json!({"action": {"hl.dsp.exec_cmd": "kitty"}, "options": {"locked": true}});
        avec(&k, "SUPER + T", kitty.clone());
        let r = Edit::Rebind("SUPER + SHIFT + Y".into());
        let fait = edit_sur(&b, &binds(), &c("SUPER + T"), &r).unwrap();
        assert_eq!(
            en_base(&k),
            [("SUPER + SHIFT + Y".to_string(), kitty.clone())]
        );
        undo_sur(&b, &fait).unwrap();
        assert_eq!(en_base(&k), [("SUPER + T".to_string(), kitty.clone())]);

        edit_sur(&b, &binds(), &c("SUPER + T"), &Edit::Disable).unwrap();
        assert_eq!(en_base(&k)[0].1, json!({"action": null}));
        edit_sur(&b, &binds(), &c("SUPER + T"), &Edit::Enable).unwrap();
        assert_eq!(en_base(&k)[0].1, kitty);

        let a = Edit::Action("hl.dsp.exec_cmd(\"hyprdesk switch\")".into());
        edit_sur(&b, &binds(), &c("SUPER + T"), &a).unwrap();
        assert_eq!(
            en_base(&k)[0].1,
            json!({"action": {"hl.dsp.exec_cmd": "hyprdesk switch"}, "options": {"locked": true}})
        );
        edit_sur(&b, &binds(), &c("SUPER + T"), &Edit::Delete).unwrap();
        assert!(en_base(&k).is_empty());
    }

    /// Prendre la touche d'un autre : lui coupé, le sien déplacé, d'un geste.
    #[test]
    fn deux_modifications_s_annulent_ensemble() {
        let k = Papier::lancer("deux");
        let b = k.base();
        let a = json!({"action": {"hl.dsp.exec_cmd": "a"}});
        let z = json!({"action": {"hl.dsp.exec_cmd": "z"}});
        avec(&k, "SUPER + a", a.clone());
        avec(&k, "SUPER + z", z.clone());
        let un = edit_sur(&b, &binds(), &c("SUPER + Z"), &Edit::Disable).unwrap();
        let r = Edit::Rebind("SUPER + Z".into());
        let deux = edit_sur(&b, &binds(), &c("SUPER + A"), &r).unwrap();
        assert_eq!(en_base(&k), [("SUPER + z".to_string(), a.clone())]);
        // Sa touche est prise : le raccourci coupé ne revient pas par-dessus.
        assert!(edit_sur(&b, &binds(), &c("SUPER + Z"), &Edit::Enable).is_err());
        undo_sur(&b, &puis(un, deux).unwrap()).unwrap();
        assert_eq!(
            en_base(&k),
            [("SUPER + a".to_string(), a), ("SUPER + z".into(), z)]
        );
        assert!(coupes(&b.lire(DOMAINE).unwrap()).is_empty());
    }
}
