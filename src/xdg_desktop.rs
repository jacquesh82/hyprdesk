//! Bureau XDG de la session (MLG-421) : `XDG_CURRENT_DESKTOP` nomme
//! « hyprdesk », que hyprdesk soit lancé dans une session Hyprland ordinaire
//! ou comme session « hyprdesk ».
//!
//! Le portail lit `hyprdesk-portals.conf` (dialogue de fichiers de hyprdesk)
//! et les applications lisent `hyprdesk-mimeapps.list` d'après cette
//! variable. Elle ne dépend plus du gestionnaire de connexion (un greeter
//! d'avant MLG-381 ne la pose pas, Hyprland met alors « Hyprland ») :
//!
//! - `env.lua` la pose pour Hyprland (`hl.env`), avant l'import dans
//!   systemd et D-Bus du bloc `hyprland.start` ([`env_line`]) ;
//! - le démon répare au démarrage une valeur qui ne nomme pas hyprdesk : son
//!   propre environnement, celui de systemd et de D-Bus, celui de Hyprland
//!   (les applications qu'il lance), et le portail relancé s'il tourne avec
//!   une valeur fausse ([`plan`], [`repair`]) ;
//! - `hyprdesk doctor` dit d'où vient la valeur et si elle a été réparée
//!   ([`service`]), d'après ce que le démon a retenu ([`Record`]).
//!
//! Sur Kinesis, la valeur est « kinesis:hyprdesk » : son bureau d'abord, pour
//! que le portail lise `kinesis-portals.conf` (partage d'écran par wlr) avant
//! `hyprdesk-portals.conf`, qui le confie à Hyprland.
//!
//! Un choix explicite (`XDG_CURRENT_DESKTOP` dans les variables
//! d'environnement de Hyprland des réglages) n'est jamais touché.

use crate::fdo_services::{Holder, Service};

pub const VAR: &str = "XDG_CURRENT_DESKTOP";
/// Valeur posée par hyprdesk : son bureau, puis celui du compositeur.
pub const VALUE: &str = "hyprdesk:Hyprland";
/// La même sur Kinesis.
pub const VALUE_KINESIS: &str = "kinesis:hyprdesk";
/// Fichier d'état du démon (dans `layout::state_dir()`).
pub const RECORD_FILE: &str = "bureau-xdg";

/// La valeur nomme-t-elle hyprdesk (bureaux séparés par « : », casse
/// ignorée, comme le portail et `mimeapps.list`) ?
pub fn names_hyprdesk(v: &str) -> bool {
    v.split(':')
        .any(|d| d.trim().eq_ignore_ascii_case("hyprdesk"))
}

/// Valeur réparée : hyprdesk en tête, les bureaux déjà déclarés gardés
/// (sans doublon), Hyprland ajouté s'il manque. `None` si elle nomme déjà
/// hyprdesk.
pub fn repaired(v: Option<&str>) -> Option<String> {
    repaired_on(crate::compositeur::actuel(), v)
}

fn repaired_on(c: crate::compositeur::Compositeur, v: Option<&str>) -> Option<String> {
    let v = v.unwrap_or("");
    if names_hyprdesk(v) {
        return None;
    }
    if c == crate::compositeur::Compositeur::Kinesis {
        return Some(VALUE_KINESIS.to_string());
    }
    let mut out: Vec<String> = vec!["hyprdesk".into()];
    for d in v.split(':').map(str::trim).filter(|d| !d.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(d)) {
            out.push(d.to_string());
        }
    }
    if !out.iter().any(|o| o.eq_ignore_ascii_case("Hyprland")) {
        out.push("Hyprland".into());
    }
    Some(out.join(":"))
}

/// Valeur choisie explicitement dans les variables d'environnement de
/// Hyprland des réglages (`hypr.env`).
pub fn explicit(env: &[(String, String)]) -> Option<&str> {
    env.iter()
        .rev()
        .find(|(k, _)| k == VAR)
        .map(|(_, v)| v.as_str())
}

/// Ligne de `env.lua` : la valeur de hyprdesk, sauf choix explicite (la
/// ligne de l'utilisateur est alors écrite avec ses autres variables).
pub fn env_line(env: &[(String, String)]) -> Option<(&'static str, &'static str)> {
    let valeur = match crate::compositeur::actuel() {
        crate::compositeur::Compositeur::Kinesis => VALUE_KINESIS,
        crate::compositeur::Compositeur::Hyprland => VALUE,
    };
    explicit(env).is_none().then_some((VAR, valeur))
}

/// Option de Hyprland qui tait l'avertissement « XDG_CURRENT_DESKTOP géré
/// de l'extérieur » : la valeur est voulue quand hyprdesk la pose.
pub const NO_CHECK: &str = "misc.disable_xdg_env_checks";

/// Options de `system.lua` qui accompagnent la ligne de `env.lua` : rien
/// sur un choix explicite, ni si l'option est déjà réglée (`opts`).
pub fn system_options(
    env: &[(String, String)],
    opts: &std::collections::BTreeMap<String, crate::tiling::OptValue>,
) -> std::collections::BTreeMap<String, crate::tiling::OptValue> {
    let mut out = std::collections::BTreeMap::new();
    if env_line(env).is_some() && !opts.contains_key(NO_CHECK) {
        out.insert(NO_CHECK.to_string(), crate::tiling::OptValue::Bool(true));
    }
    out
}

/// Ce que le démon voit au démarrage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    /// Son propre environnement (hérité de la session).
    pub own: Option<String>,
    /// L'environnement que tient systemd, vide s'il n'a pas la variable ;
    /// `None` sans systemd : `hyprdesk start` a transmis celui du démon.
    pub systemd: Option<String>,
    /// Le portail : `None` s'il ne tourne pas, sinon sa valeur (vide si
    /// absente).
    pub portal: Option<String>,
    /// Choix explicite des réglages.
    pub explicit: Option<String>,
}

/// Une cible de la réparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// L'environnement du démon (ce qu'il lit et lance lui-même).
    Daemon,
    /// L'activation D-Bus, et systemd s'il est là (portail, services activés).
    Systemd,
    /// Hyprland : les applications lancées par hyprdesk et par Hyprland.
    Hyprland,
    /// Le portail en cours, relancé pour relire ses préférences.
    Portal,
}

impl Target {
    pub fn id(self) -> &'static str {
        match self {
            Target::Daemon => "demon",
            Target::Systemd => "systemd",
            Target::Hyprland => "hyprland",
            Target::Portal => "portail",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        [
            Target::Daemon,
            Target::Systemd,
            Target::Hyprland,
            Target::Portal,
        ]
        .into_iter()
        .find(|t| t.id() == s)
    }

    pub fn label(self) -> String {
        crate::i18n::tr(match self {
            Target::Daemon => "démon",
            Target::Systemd => "programmes démarrés par la session",
            Target::Hyprland if crate::compositeur::kinesis() => "Kinesis (applications lancées)",
            Target::Hyprland => "Hyprland (applications lancées)",
            Target::Portal => "portail relancé",
        })
        .to_string()
    }
}

/// Réparation à faire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub value: String,
    pub targets: Vec<Target>,
}

/// Ce qu'il faut réparer d'après ce qui est vu. Rien sur un choix explicite,
/// ni quand tout nomme déjà hyprdesk. La valeur reçue par le démon (celle de
/// systemd à son lancement) décide de celle de Hyprland : fausse, Hyprland
/// l'est aussi (c'est lui qui l'a exportée).
pub fn plan(seen: &Seen) -> Option<Plan> {
    if seen.explicit.is_some() {
        return None;
    }
    let own_ok = seen.own.as_deref().is_some_and(names_hyprdesk);
    let systemd_ok = seen.systemd.as_deref().map_or(own_ok, names_hyprdesk);
    let portal_ok = seen.portal.as_deref().is_none_or(names_hyprdesk);
    let value = if own_ok {
        seen.own.clone().unwrap_or_default()
    } else {
        repaired(seen.own.as_deref()).unwrap_or_else(|| VALUE.to_string())
    };
    let mut targets = Vec::new();
    if !own_ok {
        targets.push(Target::Daemon);
    }
    if !systemd_ok {
        targets.push(Target::Systemd);
    }
    if !own_ok {
        targets.push(Target::Hyprland);
    }
    if !portal_ok {
        targets.push(Target::Portal);
    }
    (!targets.is_empty()).then_some(Plan { value, targets })
}

/// Ce que le démon a retenu au démarrage, pour `hyprdesk doctor`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    /// Valeur reçue par le démon (vide : absente).
    pub received: String,
    /// Valeur en place après le démarrage.
    pub value: String,
    /// Choix explicite des réglages.
    pub explicit: bool,
    /// Cibles réparées.
    pub repaired: Vec<Target>,
    /// Échecs de la réparation.
    pub failures: Vec<String>,
}

impl Record {
    pub fn to_text(&self) -> String {
        let mut s = format!(
            "recu={}\nvaleur={}\nexplicite={}\nrepare={}\n",
            self.received,
            self.value,
            u8::from(self.explicit),
            self.repaired
                .iter()
                .map(|t| t.id())
                .collect::<Vec<_>>()
                .join(",")
        );
        for f in &self.failures {
            s += &format!("echec={}\n", f.replace('\n', " "));
        }
        s
    }

    pub fn parse(text: &str) -> Self {
        let mut r = Record::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "recu" => r.received = v.to_string(),
                "valeur" => r.value = v.to_string(),
                "explicite" => r.explicit = v == "1",
                "repare" => r.repaired = v.split(',').filter_map(Target::from_id).collect(),
                "echec" => r.failures.push(v.to_string()),
                _ => {}
            }
        }
        r
    }
}

/// D'où vient la valeur de la session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Le démon n'a rien retenu (arrêté, ou version d'avant MLG-421).
    Unknown,
    /// Choix explicite des réglages.
    Explicit,
    /// Réparée par le démon au démarrage.
    Repaired,
    /// Posée par `env.lua` de hyprdesk.
    EnvLua,
    /// Posée par la session « hyprdesk » (`DesktopNames`, greeter).
    Session,
    /// Posée hors de hyprdesk.
    Outside,
}

/// Origine d'après ce que le démon a retenu, `env.lua` (porte-t-il la ligne
/// de hyprdesk ?) et la session (`XDG_SESSION_DESKTOP`).
pub fn origin(record: Option<&Record>, env_lua: bool, session: Option<&str>) -> Origin {
    let Some(r) = record else {
        return Origin::Unknown;
    };
    if r.explicit {
        Origin::Explicit
    } else if !r.repaired.is_empty() {
        Origin::Repaired
    } else if names_hyprdesk(&r.received) && env_lua {
        Origin::EnvLua
    } else if session.is_some_and(|s| s.eq_ignore_ascii_case("hyprdesk")) {
        Origin::Session
    } else {
        Origin::Outside
    }
}

/// Ligne « Bureau XDG » de la section « Services freedesktop » de doctor.
/// `systemd` : la valeur que reçoivent les services et applications activés.
pub fn service(
    record: Option<&Record>,
    systemd: Option<&str>,
    env_lua: bool,
    session: Option<&str>,
) -> Service {
    let value = systemd.unwrap_or("");
    let ok = names_hyprdesk(value);
    let o = origin(record, env_lua, session);
    let shown = if value.is_empty() {
        crate::i18n::tr("absente").to_string()
    } else {
        value.to_string()
    };
    let by = match (o, record) {
        (Origin::Unknown, _) | (Origin::Repaired, None) => {
            crate::i18n::tr("démon non lancé : non vérifiée").to_string()
        }
        (Origin::Explicit, _) => {
            crate::i18n::tr("choix explicite des réglages (hypr.env)").to_string()
        }
        (Origin::Repaired, Some(r)) => crate::tr!(
            "réparée au démarrage du démon, reçue {v} ; réparé : {t}",
            v = if r.received.is_empty() {
                crate::i18n::tr("absente").to_string()
            } else {
                r.received.clone()
            },
            t = r
                .repaired
                .iter()
                .map(|t| t.label())
                .collect::<Vec<_>>()
                .join(", ")
        )
        .to_string(),
        (Origin::EnvLua, _) => crate::i18n::tr("posée par env.lua de hyprdesk").to_string(),
        (Origin::Session, _) => {
            crate::i18n::tr("posée par la session « hyprdesk » (DesktopNames)").to_string()
        }
        (Origin::Outside, _) => crate::i18n::tr("posée hors de hyprdesk").to_string(),
    };
    let mut notes = Vec::new();
    if !ok {
        // Valeur fausse : l'origine passe dans la précision.
        notes.push(by.clone());
        notes.push(if o == Origin::Explicit {
            crate::i18n::tr(
                "ne nomme pas hyprdesk : le dialogue de fichiers et les applications par défaut de hyprdesk ne sont pas lus",
            )
            .to_string()
        } else {
            crate::i18n::tr(
                "ne nomme pas hyprdesk : relancer le démon (hyprdesk restart) pour la réparer",
            )
            .to_string()
        });
    }
    if let Some(r) = record {
        for f in &r.failures {
            notes.push(crate::tr!("échec : {f}", f = f.clone()).to_string());
        }
    }
    Service {
        label: "Bureau XDG",
        what: format!("{VAR}={shown}"),
        ours: true,
        off: false,
        holder: if ok {
            Holder::Hyprdesk(by)
        } else if value.is_empty() {
            Holder::Free
        } else {
            Holder::Other(value.to_string())
        },
        note: (!notes.is_empty()).then(|| notes.join(" ; ")),
    }
}

// --- Effets ------------------------------------------------------------------

/// Valeur de `name` dans une liste `NOM=valeur`.
pub fn env_value(listing: &[String], name: &str) -> Option<String> {
    listing
        .iter()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
        .map(str::to_string)
}

/// Valeur que systemd donne aux programmes qu'il démarre, vide s'il ne l'a
/// pas ; `None` s'il n'est pas là.
pub fn systemd_value() -> Option<String> {
    let liste: Vec<String> = crate::bus::propriété(
        crate::bus::Bus::Session,
        crate::bus::Activation::Jamais,
        crate::bus::Cible {
            nom: "org.freedesktop.systemd1",
            chemin: "/org/freedesktop/systemd1",
            iface: "org.freedesktop.systemd1.Manager",
        },
        "Environment",
    )?;
    Some(env_value(&liste, VAR).unwrap_or_default())
}

/// `env.lua` porte-t-il la ligne de hyprdesk ?
pub fn env_lua_has_line(config_path: &std::path::Path) -> bool {
    let p = config_path
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .join("env.lua");
    std::fs::read_to_string(p)
        .map(|s| s.contains(&format!("hl.env(\"{VAR}\", \"{VALUE}\")")))
        .unwrap_or(false)
}

/// Relevé du démon.
pub fn read_record() -> Option<Record> {
    std::fs::read_to_string(crate::layout::state_dir().join(RECORD_FILE))
        .ok()
        .map(|t| Record::parse(&t))
}

/// Au tout début du démon, avant tout fil : ce qu'il voit, et son propre
/// environnement réparé (les lectures et lancements du démon suivent).
pub fn prepare(explicit_value: Option<String>) -> (Seen, Option<Plan>) {
    let seen = Seen {
        own: std::env::var(VAR).ok(),
        systemd: systemd_value(),
        portal: crate::filedialog::portail_en_cours().map(|env| {
            env.into_iter()
                .find(|(k, _)| k == VAR)
                .map(|(_, v)| v)
                .unwrap_or_default()
        }),
        explicit: explicit_value,
    };
    let p = plan(&seen);
    if let Some(p) = &p
        && p.targets.contains(&Target::Daemon)
    {
        // SAFETY : appelé au début du démon, avant la création de tout fil
        // (comme `theme_engine::env::inject_session`).
        unsafe { std::env::set_var(VAR, &p.value) };
    }
    (seen, p)
}

/// Pose la valeur dans l'environnement de Hyprland (`hl.env` à chaud) :
/// les applications qu'il lance, celles de hyprdesk comprises, la reçoivent.
fn hyprland_env(value: &str) -> Result<(), String> {
    let r = hyprpanel_core::ipc::eval(&format!(
        "hl.env(\"{VAR}\", \"{}\")",
        hyprpanel_core::ipc::lua_escape(value)
    ))
    .map_err(|e| format!("{} : {e}", crate::compositeur::actuel().nom()))?;
    if r.trim() == "ok" {
        Ok(())
    } else {
        Err(format!(
            "{} : {}",
            crate::compositeur::actuel().nom(),
            r.trim()
        ))
    }
}

/// Le reste de la réparation (une fois le verrou du démon pris), et le
/// relevé écrit pour doctor.
pub fn repair(seen: &Seen, plan: Option<&Plan>) -> Record {
    let mut r = Record {
        received: seen.own.clone().unwrap_or_default(),
        value: seen
            .explicit
            .clone()
            .or_else(|| seen.own.clone())
            .unwrap_or_default(),
        explicit: seen.explicit.is_some(),
        ..Default::default()
    };
    if let Some(p) = plan {
        r.value = p.value.clone();
        let pair = format!("{VAR}={}", p.value);
        for t in &p.targets {
            let done = match t {
                Target::Daemon => Ok(()),
                Target::Systemd => {
                    let c = hyprdesk_hote::hote().transmettre(&[&pair]);
                    match c.préparer().status() {
                        Ok(s) if s.success() => Ok(()),
                        Ok(s) => Err(format!("{} : {s}", c.programme)),
                        Err(e) => Err(format!("{} : {e}", c.programme)),
                    }
                }
                Target::Hyprland => hyprland_env(&p.value),
                Target::Portal => crate::bus::relancer(crate::portal_relance::FRONTEND),
            };
            match done {
                Ok(()) => r.repaired.push(*t),
                Err(e) => r.failures.push(e),
            }
        }
    }
    // Hyprland ne se lit pas (son environnement courant n'est pas dans
    // /proc) : tenu d'accord à chaque démarrage, sans compter comme une
    // réparation. Une session réparée à la main (systemctl set-environment)
    // laisse sinon « Hyprland » aux applications qu'il lance.
    if !r.explicit
        && names_hyprdesk(&r.value)
        && !r.repaired.contains(&Target::Hyprland)
        && let Err(e) = hyprland_env(&r.value)
    {
        tracing::debug!("{e}");
    }
    let dir = crate::layout::state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(RECORD_FILE), r.to_text());
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinesis_passe_avant_hyprdesk() {
        use crate::compositeur::Compositeur::{Hyprland, Kinesis};
        assert_eq!(
            repaired_on(Kinesis, Some("kinesis")).as_deref(),
            Some(VALUE_KINESIS)
        );
        assert_eq!(repaired_on(Kinesis, None).as_deref(), Some(VALUE_KINESIS));
        assert_eq!(repaired_on(Kinesis, Some(VALUE_KINESIS)), None);
        assert_eq!(
            repaired_on(Hyprland, Some("Hyprland")).as_deref(),
            Some(VALUE)
        );
    }

    #[test]
    fn nomme_hyprdesk() {
        assert!(names_hyprdesk("hyprdesk:Hyprland"));
        assert!(names_hyprdesk("Hyprland:HyprDesk"));
        assert!(!names_hyprdesk("Hyprland"));
        assert!(!names_hyprdesk(""));
        assert!(!names_hyprdesk("hyprdesktop"));
    }

    #[test]
    fn valeur_reparee() {
        assert_eq!(repaired(None).as_deref(), Some(VALUE));
        assert_eq!(repaired(Some("")).as_deref(), Some(VALUE));
        assert_eq!(repaired(Some("Hyprland")).as_deref(), Some(VALUE));
        assert_eq!(
            repaired(Some("hyprland:GNOME")).as_deref(),
            Some("hyprdesk:hyprland:GNOME"),
            "les bureaux déclarés restent, sans doublon de Hyprland"
        );
        assert_eq!(
            repaired(Some("sway")).as_deref(),
            Some("hyprdesk:sway:Hyprland")
        );
        assert_eq!(repaired(Some("hyprdesk:Hyprland")), None);
    }

    #[test]
    fn ligne_de_env_lua_sauf_choix_explicite() {
        assert_eq!(env_line(&[]), Some((VAR, VALUE)));
        let env = vec![("XDG_CURRENT_DESKTOP".to_string(), "Hyprland".to_string())];
        assert_eq!(env_line(&env), None);
        assert_eq!(explicit(&env), Some("Hyprland"));
    }

    #[test]
    fn avertissement_de_hyprland_tu_sauf_reglage() {
        use crate::tiling::OptValue;
        use std::collections::BTreeMap;
        let o = system_options(&[], &BTreeMap::new());
        assert_eq!(o.get(NO_CHECK), Some(&OptValue::Bool(true)));
        let mut regle = BTreeMap::new();
        regle.insert(NO_CHECK.to_string(), OptValue::Bool(false));
        assert!(system_options(&[], &regle).is_empty());
        let env = vec![(VAR.to_string(), "Hyprland".to_string())];
        assert!(system_options(&env, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn plan_greeter_ancien() {
        // Greeter 0.1.2 : rien posé, Hyprland a mis « Hyprland », exporté
        // partout ; le portail tourne avec.
        let seen = Seen {
            own: Some("Hyprland".into()),
            systemd: Some("Hyprland".into()),
            portal: Some("Hyprland".into()),
            explicit: None,
        };
        let p = plan(&seen).unwrap();
        assert_eq!(p.value, VALUE);
        assert_eq!(
            p.targets,
            vec![
                Target::Daemon,
                Target::Systemd,
                Target::Hyprland,
                Target::Portal
            ]
        );
    }

    #[test]
    fn plan_rien_a_faire_ou_portail_seul() {
        let bon = Seen {
            own: Some(VALUE.into()),
            systemd: Some(VALUE.into()),
            portal: None,
            explicit: None,
        };
        assert_eq!(plan(&bon), None);
        // Portail lancé avant l'import : seul lui est relancé.
        let p = plan(&Seen {
            portal: Some(String::new()),
            ..bon.clone()
        })
        .unwrap();
        assert_eq!(p.targets, vec![Target::Portal]);
        assert_eq!(p.value, VALUE);
        // systemd remis à zéro à la main : lui seul.
        let p = plan(&Seen {
            systemd: Some(String::new()),
            ..bon.clone()
        })
        .unwrap();
        assert_eq!(p.targets, vec![Target::Systemd]);
        // Sans systemd, l'environnement du démon fait foi.
        let sans = Seen {
            systemd: None,
            ..bon.clone()
        };
        assert_eq!(plan(&sans), None);
        let p = plan(&Seen {
            own: Some("Hyprland".into()),
            ..sans
        })
        .unwrap();
        assert!(p.targets.contains(&Target::Systemd));
    }

    #[test]
    fn plan_choix_explicite_jamais_touche() {
        let seen = Seen {
            own: Some("Hyprland".into()),
            systemd: Some("Hyprland".into()),
            portal: Some("Hyprland".into()),
            explicit: Some("Hyprland".into()),
        };
        assert_eq!(plan(&seen), None);
    }

    #[test]
    fn releve_aller_retour() {
        let r = Record {
            received: "Hyprland".into(),
            value: VALUE.into(),
            explicit: false,
            repaired: vec![Target::Daemon, Target::Systemd, Target::Portal],
            failures: vec!["Hyprland : refus\nsur deux lignes".into()],
        };
        let back = Record::parse(&r.to_text());
        assert_eq!(back.received, "Hyprland");
        assert_eq!(back.value, VALUE);
        assert_eq!(back.repaired, r.repaired);
        assert_eq!(back.failures, vec!["Hyprland : refus sur deux lignes"]);
        assert_eq!(Record::parse(""), Record::default());
    }

    #[test]
    fn origine_de_la_valeur() {
        let named = Record {
            received: VALUE.into(),
            value: VALUE.into(),
            ..Default::default()
        };
        assert_eq!(origin(None, true, None), Origin::Unknown);
        assert_eq!(origin(Some(&named), true, None), Origin::EnvLua);
        assert_eq!(
            origin(Some(&named), false, Some("hyprdesk")),
            Origin::Session
        );
        assert_eq!(
            origin(Some(&named), false, Some("hyprland")),
            Origin::Outside
        );
        let rep = Record {
            received: "Hyprland".into(),
            repaired: vec![Target::Systemd],
            ..named.clone()
        };
        assert_eq!(origin(Some(&rep), true, Some("hyprdesk")), Origin::Repaired);
        let exp = Record {
            explicit: true,
            ..named
        };
        assert_eq!(origin(Some(&exp), true, None), Origin::Explicit);
    }

    #[test]
    fn ligne_de_doctor() {
        let rep = Record {
            received: String::new(),
            value: VALUE.into(),
            repaired: vec![Target::Daemon, Target::Systemd],
            ..Default::default()
        };
        let s = service(Some(&rep), Some(VALUE), false, Some("hyprdesk"));
        assert_eq!(s.what, "XDG_CURRENT_DESKTOP=hyprdesk:Hyprland");
        match &s.holder {
            Holder::Hyprdesk(by) => {
                assert!(by.contains("réparée"), "{by}");
                assert!(by.contains("démarrés par la session"), "{by}");
            }
            h => panic!("{h:?}"),
        }
        assert_eq!(s.note, None);
        // Valeur fausse, démon arrêté : dit, avec quoi faire.
        let s = service(None, Some("Hyprland"), true, None);
        assert_eq!(s.holder, Holder::Other("Hyprland".into()));
        let n = s.note.unwrap();
        assert!(n.contains("non vérifiée"), "{n}");
        assert!(n.contains("hyprdesk restart"), "{n}");
        // Absente : personne ne la tient.
        let s = service(None, None, false, None);
        assert_eq!(s.holder, Holder::Free);
        assert_eq!(s.what, "XDG_CURRENT_DESKTOP=absente");
        // Échec de la réparation : dit.
        let echec = Record {
            failures: vec!["dbus-update-activation-environment : absent".into()],
            ..rep
        };
        let s = service(Some(&echec), Some(VALUE), false, None);
        assert!(
            s.note
                .unwrap()
                .contains("dbus-update-activation-environment")
        );
    }

    #[test]
    fn valeur_dans_la_liste_de_systemd() {
        let l = [
            "HOME=/home/moi",
            "XDG_CURRENT_DESKTOPX=non",
            "XDG_CURRENT_DESKTOP=hyprdesk:Hyprland",
        ]
        .map(String::from);
        assert_eq!(env_value(&l, VAR).as_deref(), Some(VALUE));
        assert_eq!(env_value(&l[..1], VAR), None);
    }
}
