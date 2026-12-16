//! Paquet intégré « Terminal » (MLG-454) : l'essentiel des réglages de
//! HyprTerm. HyprTerm est autonome et garde ses réglages ; la page les lit
//! et les change par sa ligne de commande (`hyprterm config`, `hyprterm
//! plugin`), dont la sortie JSON donne libellés, bornes et choix. Le reste
//! (raccourcis, couleurs, mots de passe) est dans ses Préférences.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::collections::HashMap;

use iced::widget::{Space, button, column, container, pick_list, row, text, text_input};
use iced::{Alignment, Element, Length, Task};
use serde_json::Value;

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "terminal",
    label: "Terminal",
    icon: "utilities-terminal",
    summary: "HyprTerm : profil, texte, fond, complétion, commande à distance et plugins.",
    builtin: true,
};

/// Réglages d'un profil montrés ici ; les autres sont dans les Préférences
/// de HyprTerm.
const PROFIL: &[&str] = &[
    "font",
    "size",
    "line_height",
    "opacity",
    "follow_theme",
    "cursor",
    "scrollback",
    "command",
    "bell",
];

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Terminal(m)))
}

/// Un choix d'une liste déroulante : valeur, libellé.
#[derive(Debug, Clone, PartialEq)]
pub struct Choix(pub String, pub String);

impl std::fmt::Display for Choix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// Forme d'un réglage, telle que HyprTerm la décrit.
#[derive(Debug, Clone, PartialEq)]
pub enum Forme {
    Bascule(bool),
    Nombre {
        valeur: f64,
        min: f64,
        max: f64,
        pas: f64,
        /// 0 veut dire « celle du thème », d'ordinaire cette valeur.
        auto: Option<f64>,
    },
    Texte(String),
    Liste(String, Vec<Choix>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reglage {
    pub clé: String,
    pub libellé: String,
    pub forme: Forme,
    /// Changé (dans les préférences ou à la main) : « Revenir » le remet.
    pub changé: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plugin {
    pub id: String,
    pub nom: String,
    pub aide: String,
    pub actif: bool,
    /// Ce qu'il peut faire, en clair.
    pub peut: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lecture {
    pub généraux: Vec<Reglage>,
    /// Profil (nom, libellé) et ses réglages.
    pub profils: Vec<(Choix, Vec<Reglage>)>,
    pub plugins: Vec<Plugin>,
    /// Lignes des fichiers de réglages que HyprTerm n'a pas pu lire.
    pub erreurs: Vec<String>,
}

#[derive(Default)]
pub struct State {
    /// `None` : pas encore lu.
    pub lu: Option<Result<Lecture, String>>,
    pub profil: String,
    /// Saisies en cours, par clé de réglage.
    pub saisies: HashMap<String, String>,
    pub issue: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Result<Lecture, String>),
    Profil(String),
    Saisie(String, String),
    /// Change un réglage de HyprTerm.
    Set(String, String),
    /// Revient à la valeur de départ.
    Unset(String),
    Plugin(String, bool),
    /// Ouvrir les Préférences de HyprTerm.
    Preferences,
    /// Ouvrir HyprStore sur HyprTerm (il manque).
    Installer,
    Done(Result<(), String>),
}

fn chaine(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        // Une commande : ses mots.
        Value::Array(a) => a.iter().map(chaine).collect::<Vec<_>>().join(" "),
        v => v.to_string(),
    }
}

fn reglage(v: &Value, profils: &[Choix]) -> Option<Reglage> {
    let clé = v["key"].as_str()?.to_string();
    let valeur = &v["value"];
    let forme = match v["type"].as_str()? {
        "bool" => Forme::Bascule(valeur.as_bool()?),
        "number" => Forme::Nombre {
            valeur: valeur.as_f64()?,
            min: v["min"].as_f64()?,
            max: v["max"].as_f64()?,
            pas: v["step"].as_f64()?,
            auto: v["auto"].as_f64(),
        },
        "choice" => Forme::Liste(
            chaine(valeur),
            v["choices"]
                .as_array()?
                .iter()
                .map(|c| Choix(chaine(&c["value"]), chaine(&c["label"])))
                .collect(),
        ),
        _ if clé == "default_profile" => Forme::Liste(chaine(valeur), profils.to_vec()),
        _ => Forme::Texte(chaine(valeur)),
    };
    Some(Reglage {
        clé,
        libellé: chaine(&v["label"]),
        forme,
        changé: v["origin"].as_str() == Some("settings"),
    })
}

/// Lit la sortie de `hyprterm config list --json`.
fn comprendre(json: &str) -> Result<Lecture, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let liste = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let noms: Vec<Choix> = liste(&v["profiles"])
        .iter()
        .map(|p| Choix(chaine(&p["name"]), chaine(&p["label"])))
        .collect();
    let profils = liste(&v["profiles"])
        .iter()
        .zip(&noms)
        .map(|(p, nom)| {
            let r = liste(&p["settings"])
                .iter()
                .filter_map(|s| reglage(s, &noms))
                .filter(|r| {
                    let court = r.clé.rsplit('.').next().unwrap_or_default();
                    PROFIL.contains(&court)
                })
                .collect();
            (nom.clone(), r)
        })
        .collect();
    Ok(Lecture {
        généraux: liste(&v["settings"])
            .iter()
            .filter_map(|s| reglage(s, &noms))
            .collect(),
        profils,
        plugins: liste(&v["plugins"])
            .iter()
            .filter_map(|p| {
                Some(Plugin {
                    id: p["id"].as_str()?.to_string(),
                    nom: chaine(&p["name"]),
                    aide: chaine(&p["description"]),
                    actif: p["enabled"].as_bool().unwrap_or(false),
                    peut: liste(&p["permissions"])
                        .iter()
                        .map(|p| chaine(&p["label"]))
                        .collect(),
                })
            })
            .collect(),
        erreurs: liste(&v["errors"]).iter().map(chaine).collect(),
    })
}

/// Lance HyprTerm avec `args` et rend ce qu'il écrit.
fn hyprterm(args: &[&str]) -> Result<String, String> {
    let bin = crate::companion::path(crate::companion::TERM)
        .unwrap_or_else(|| crate::companion::TERM.into());
    let out = std::process::Command::new(bin)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(e.strip_prefix("hyprterm : ").unwrap_or(&e).to_string())
    }
}

/// Un geste hors du fil de l'interface.
fn tache<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
    m: impl Fn(Result<T, String>) -> Msg + Send + 'static,
) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(f)
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r)
        },
        move |r| wrap(m(r)),
    )
}

pub fn load() -> Task<UiMsg> {
    if crate::companion::term_command(&[]).is_none() {
        return Task::none();
    }
    tache(
        || hyprterm(&["config", "list", "--json"]).and_then(|s| comprendre(&s)),
        Msg::Loaded,
    )
}

/// Nombre écrit sans zéros inutiles, arrondi au centième.
fn nombre(v: f64) -> String {
    ((v * 100.0).round() / 100.0).to_string()
}

impl App {
    pub(in crate::ui) fn terminal_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let tr = |t: &str| crate::i18n::tr(t).to_string();
        let small = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let warn = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(crate::ui::tone::warning())
                .width(Length::Fill)
        };
        let btn = |label: &str, m: UiMsg| {
            self.focusable(
                button(
                    text(tr(label))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 12])
                .style(button::secondary)
                .on_press(m),
            )
        };
        if crate::companion::term_command(&[]).is_none() {
            let mut col = column![warn(tr("HyprTerm n'est pas installé."))].spacing(10);
            if crate::companion::store_command(&[]).is_some() {
                col = col.push(btn("Installer avec HyprStore…", wrap(Msg::Installer)));
            }
            return col.into();
        }
        let Some(s) = self.panel.as_ref().map(|p| &p.terminal) else {
            return Space::new().into();
        };
        let l = match &s.lu {
            None => return small(tr("Lecture…")).into(),
            Some(Err(e)) => {
                return warn(crate::tr!("HyprTerm ne répond pas : {e}", e = e)).into();
            }
            Some(Ok(l)) => l,
        };
        let mut col = column![
            small(tr(
                "Les réglages de HyprTerm, appliqués aussitôt à ses fenêtres ouvertes. Raccourcis, couleurs et mots de passe : dans ses Préférences.",
            )),
            btn("Ouvrir les préférences de HyprTerm…", wrap(Msg::Preferences)),
        ]
        .spacing(10);
        if let Some(e) = &s.issue {
            col = col.push(warn(e.clone()));
        }
        for e in &l.erreurs {
            col = col.push(warn(e.clone()));
        }
        col = col.push(self.section("Comportement"));
        for r in &l.généraux {
            col = col.push(self.terminal_reglage(s, r));
        }
        col = col.push(self.section("Profil"));
        let courant = l
            .profils
            .iter()
            .find(|(c, _)| c.0 == s.profil)
            .or(l.profils.first());
        if let Some((choix, reglages)) = courant {
            if l.profils.len() > 1 {
                let noms: Vec<Choix> = l.profils.iter().map(|(c, _)| c.clone()).collect();
                col = col.push(
                    self.choosable(
                        pick_list(noms, Some(choix.clone()), |c| wrap(Msg::Profil(c.0)))
                            .font(self.font)
                            .text_size(crate::ui::tokens::ts(13.0)),
                    ),
                );
            }
            for r in reglages {
                col = col.push(self.terminal_reglage(s, r));
            }
        }
        col = col.push(self.section("Plugins de HyprTerm"));
        for p in &l.plugins {
            let id = p.id.clone();
            col = col.push(
                self.focusable(
                    self.toggle(p.actif)
                        .label(p.nom.clone())
                        .on_toggle(move |v| wrap(Msg::Plugin(id.clone(), v))),
                ),
            );
            let aide = if p.peut.is_empty() {
                p.aide.clone()
            } else {
                format!(
                    "{}\n{}",
                    p.aide,
                    crate::tr!("Peut : {l}", l = p.peut.join(", "))
                )
            };
            col = col.push(small(aide));
        }
        col.push(Space::new().height(4)).into()
    }

    /// Une ligne : libellé, commande, retour à la valeur de départ.
    fn terminal_reglage<'a>(&'a self, s: &'a State, r: &'a Reglage) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let clé = r.clé.clone();
        let champ = |valeur: &str, largeur: f32| {
            let (c1, c2) = (clé.clone(), clé.clone());
            let saisie = s.saisies.get(&r.clé).cloned();
            let montré = saisie.unwrap_or_else(|| valeur.to_string());
            let envoi = montré.clone();
            let vide = match r.forme {
                Forme::Nombre { auto: Some(_), .. } => crate::i18n::tr("thème"),
                _ => "",
            };
            text_input(vide, &montré)
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .on_input(move |v| wrap(Msg::Saisie(c1.clone(), v)))
                .on_submit(wrap(Msg::Set(c2, envoi)))
                .padding(6)
                .width(largeur)
        };
        let commande: Element<'a, UiMsg> = match &r.forme {
            Forme::Bascule(v) => self.focusable(
                self.toggle(*v)
                    .on_toggle(move |v| wrap(Msg::Set(clé.clone(), v.to_string()))),
            ),
            Forme::Nombre {
                valeur,
                min,
                max,
                pas,
                auto,
            } => {
                let thème = auto.filter(|_| *valeur == 0.0);
                let départ = thème.unwrap_or(*valeur);
                let montré = if thème.is_some() {
                    String::new()
                } else {
                    nombre(*valeur)
                };
                let pas_à = |signe: &'static str, v: f64| {
                    let v = v.clamp(*min, *max);
                    self.focusable(
                        button(
                            text(signe)
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0)),
                        )
                        .padding([3, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::Set(r.clé.clone(), nombre(v)))),
                    )
                };
                row![
                    pas_à("−", départ - pas),
                    champ(&montré, 70.0).align_x(Alignment::Center),
                    pas_à("+", départ + pas),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .into()
            }
            Forme::Texte(v) => champ(v, 220.0).into(),
            Forme::Liste(v, choix) => {
                let choisi = choix.iter().find(|c| c.0 == *v).cloned();
                self.choosable(
                    pick_list(choix.clone(), choisi, move |c| {
                        wrap(Msg::Set(clé.clone(), c.0))
                    })
                    .font(self.font)
                    .text_size(crate::ui::tokens::ts(13.0)),
                )
            }
        };
        let revenir: Element<'a, UiMsg> = if r.changé {
            self.focusable(
                button(
                    text(crate::i18n::tr("Revenir"))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(11.0)),
                )
                .padding([3, 8])
                .style(button::text)
                .on_press(wrap(Msg::Unset(r.clé.clone()))),
            )
        } else {
            Space::new().into()
        };
        row![
            text(r.libellé.clone())
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.fg)
                .width(Length::Fill),
            commande,
            container(revenir).width(70),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }

    pub(in crate::ui) fn terminal_update(&mut self, m: Msg) -> Task<UiMsg> {
        let Some(s) = self.panel.as_mut().map(|p| &mut p.terminal) else {
            return Task::none();
        };
        let ouvrir = |cmd: Option<String>| match cmd {
            Some(cmd) => tache(
                move || crate::hypr::exec(&cmd).map_err(|e| e.to_string()),
                Msg::Done,
            ),
            None => Task::none(),
        };
        match m {
            Msg::Loaded(r) => {
                s.lu = Some(r);
                Task::none()
            }
            Msg::Profil(p) => {
                s.profil = p;
                s.saisies.clear();
                Task::none()
            }
            Msg::Saisie(clé, v) => {
                s.saisies.insert(clé, v);
                Task::none()
            }
            Msg::Set(clé, v) => {
                s.saisies.remove(&clé);
                tache(
                    move || hyprterm(&["config", "set", &clé, &v]).map(|_| ()),
                    Msg::Done,
                )
            }
            Msg::Unset(clé) => {
                s.saisies.remove(&clé);
                tache(
                    move || hyprterm(&["config", "unset", &clé]).map(|_| ()),
                    Msg::Done,
                )
            }
            Msg::Plugin(id, on) => tache(
                move || {
                    let mot = if on { "enable" } else { "disable" };
                    hyprterm(&["plugin", mot, &id]).map(|_| ())
                },
                Msg::Done,
            ),
            Msg::Preferences => ouvrir(crate::companion::term_command(&["--preferences"])),
            Msg::Installer => ouvrir(crate::companion::store_command(&["--search", "hyprterm"])),
            Msg::Done(r) => {
                s.issue = r.err();
                load()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"version":1,"errors":["hyprterm.lua : x"],
      "settings":[
        {"key":"default_profile","label":"Profil","type":"text","value":"default","origin":"default"},
        {"key":"completion","label":"Complétion","type":"bool","value":true,"origin":"settings"}],
      "profiles":[{"name":"default","label":"Par défaut","settings":[
        {"key":"profile.default.size","label":"Taille","type":"number","min":0,"max":72,"step":1,"value":13,"origin":"file"},
        {"key":"profile.default.command","label":"Programme","type":"command","value":["ssh","a"],"origin":"default"},
        {"key":"profile.default.padding","label":"Marge","type":"number","min":0,"max":60,"step":1,"value":6,"origin":"default"}]}],
      "plugins":[{"id":"ssh","name":"SSH","description":"Hôtes","enabled":true,
        "permissions":[{"name":"exec","label":"Lancer"}]}]}"#;

    #[test]
    fn schema_compris() {
        let l = comprendre(JSON).unwrap();
        let défaut = Choix("default".into(), "Par défaut".into());
        assert_eq!(
            l.généraux[0].forme,
            Forme::Liste("default".into(), vec![défaut.clone()])
        );
        assert!(l.généraux[1].changé);
        let (nom, r) = &l.profils[0];
        assert_eq!(*nom, défaut);
        // La marge n'est pas montrée ici ; une valeur écrite à la main dans
        // hyprterm.lua ne se retire pas d'ici.
        assert_eq!(r.len(), 2);
        assert!(!r[0].changé);
        assert_eq!(r[1].forme, Forme::Texte("ssh a".into()));
        assert_eq!(l.plugins[0].peut, ["Lancer"]);
        assert_eq!(l.erreurs.len(), 1);
        assert!(comprendre("pas du json").is_err());
    }

    #[test]
    fn nombres_courts() {
        assert_eq!(nombre(1.25 + 0.05), "1.3");
        assert_eq!(nombre(13.0), "13");
    }
}
