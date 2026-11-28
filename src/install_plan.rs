//! Mode d'installation et plan de l'installation (MLG-423).
//!
//! Deux modes, choisis à l'installation et retenus par la clé `install_mode` :
//!
//! - [`Mode::Full`] (bureau complet) : écran de connexion hyprdesk (greetd),
//!   session « hyprdesk » dans `wayland-sessions` ;
//! - [`Mode::Hyprland`] (dans Hyprland) : la session Hyprland de
//!   l'utilisateur et son gestionnaire de connexion restent.
//!
//! Dans les deux, hyprdesk démarre par hyprland.lua et tient le dialogue de
//! fichiers, les applications par défaut et les portails
//! (`crate::xdg_desktop`). Le mode se change en relançant l'installation.
//!
//! Le plan (choix et étapes) a une seule source, `scripts/install-plan.sh` :
//! `scripts/install.sh --plan [options]` l'imprime en lignes séparées par des
//! tabulations ([`parse`]), que l'assistant iced lit pour poser les mêmes
//! questions que l'assistant texte et suivre les mêmes étapes ; ses réponses
//! redeviennent des options de `install.sh` ([`Plan::args`]).

/// Version du format de `install.sh --plan` comprise ici.
pub const FORMAT: u32 = 1;

/// Mode d'installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Full,
    Hyprland,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Full, Mode::Hyprland];

    /// `full` ou `hyprland` (casse et blancs ignorés).
    pub fn parse(s: &str) -> Option<Mode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "full" => Some(Mode::Full),
            "hyprland" => Some(Mode::Hyprland),
            _ => None,
        }
    }

    /// Valeur de la clé `install_mode` et de `install.sh --mode`.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Full => "full",
            Mode::Hyprland => "hyprland",
        }
    }

    pub fn label(self) -> String {
        match self {
            Mode::Full => crate::tr!("bureau complet").to_string(),
            Mode::Hyprland => crate::tr!("dans Hyprland").to_string(),
        }
    }

    /// Ce que le mode installe ou garde.
    pub fn detail(self) -> String {
        match self {
            Mode::Full => crate::tr!(
                "écran de connexion hyprdesk (greetd), session « hyprdesk », hyprdesk par défaut pour les services du bureau"
            )
            .to_string(),
            Mode::Hyprland => crate::tr!(
                "votre session Hyprland et votre gestionnaire de connexion restent ; hyprdesk démarre depuis hyprland.lua"
            )
            .to_string(),
        }
    }
}

/// Valeur acceptée par la clé `install_mode` : un mode, ou vide (non retenu).
pub fn valid(s: &str) -> bool {
    s.trim().is_empty() || Mode::parse(s).is_some()
}

/// Mode retenu par la configuration (vide : installation d'avant MLG-423,
/// ou paquet installé sans `install.sh`).
pub fn retained(value: &str) -> Option<Mode> {
    Mode::parse(value)
}

/// Type d'un choix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Une valeur parmi les options.
    Enum,
    /// Oui (`1`) ou non (`0`).
    Bool,
    /// Texte libre ; les options sont des suggestions.
    Text,
}

/// Ce que l'interface fait d'un choix ou d'une option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Question posée.
    Offered,
    /// Déjà en place : montré, pas demandé.
    Kept,
    /// Pas proposé ; le détail dit pourquoi.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Opt {
    pub value: String,
    pub state: State,
    pub label: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub id: String,
    pub kind: Kind,
    pub state: State,
    /// Valeur par défaut, d'après les options déjà données et les sondes.
    pub value: String,
    /// `--x` (enum, text) ou `<si oui>|<si non>` (bool).
    pub arg: String,
    pub label: String,
    pub detail: String,
    pub options: Vec<Opt>,
}

impl Choice {
    /// Options de `install.sh` pour cette valeur.
    pub fn args_for(&self, value: &str) -> Vec<String> {
        match self.kind {
            Kind::Bool => {
                let (on, off) = self.arg.split_once('|').unwrap_or((self.arg.as_str(), ""));
                let a = if value == "1" { on } else { off };
                a.split_whitespace().map(str::to_string).collect()
            }
            Kind::Enum | Kind::Text => {
                if self.arg.is_empty() || value.is_empty() {
                    Vec::new()
                } else {
                    vec![self.arg.clone(), value.to_string()]
                }
            }
        }
    }

    /// La valeur est-elle permise (option proposée pour un enum) ?
    pub fn accepts(&self, value: &str) -> bool {
        match self.kind {
            Kind::Bool => matches!(value, "0" | "1"),
            Kind::Enum => self
                .options
                .iter()
                .any(|o| o.value == value && o.state == State::Offered),
            Kind::Text => !value.trim().is_empty() && !value.contains(char::is_whitespace),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub id: String,
    pub icon: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub choices: Vec<Choice>,
    pub steps: Vec<Step>,
}

impl Plan {
    pub fn choice(&self, id: &str) -> Option<&Choice> {
        self.choices.iter().find(|c| c.id == id)
    }

    /// Options de `install.sh` pour les réponses données (`id`, valeur) ;
    /// un choix sans réponse garde sa valeur par défaut. Seuls les choix
    /// proposés en donnent, comme dans l'assistant texte ; une réponse
    /// refusée par [`Choice::accepts`] est une erreur.
    pub fn args(&self, answers: &[(&str, &str)]) -> Result<Vec<String>, String> {
        if let Some((id, _)) = answers.iter().find(|(id, _)| self.choice(id).is_none()) {
            return Err(crate::tr!("choix inconnu : {id}", id = id.to_string()));
        }
        let mut out = Vec::new();
        for c in self.choices.iter().filter(|c| c.state == State::Offered) {
            let v = answers
                .iter()
                .rev()
                .find(|(id, _)| *id == c.id)
                .map(|(_, v)| *v)
                .unwrap_or(c.value.as_str());
            if !c.accepts(v) {
                return Err(crate::tr!(
                    "{id} : valeur « {v} » refusée",
                    id = c.id.clone(),
                    v = v.to_string()
                ));
            }
            out.extend(c.args_for(v));
        }
        Ok(out)
    }
}

fn kind(s: &str) -> Option<Kind> {
    match s {
        "enum" => Some(Kind::Enum),
        "bool" => Some(Kind::Bool),
        "text" => Some(Kind::Text),
        _ => None,
    }
}

fn state(s: &str) -> Option<State> {
    match s {
        "offered" => Some(State::Offered),
        "kept" => Some(State::Kept),
        "unavailable" => Some(State::Unavailable),
        _ => None,
    }
}

/// Lit la sortie de `install.sh --plan`. Une ligne d'un genre inconnu est
/// sautée (format étendu plus tard) ; une ligne connue mal formée, une
/// option sans son choix ou une version de format différente sont des
/// erreurs.
pub fn parse(text: &str) -> Result<Plan, String> {
    let mut plan = Plan::default();
    let mut version = None;
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let bad = || {
            crate::tr!(
                "plan d'installation illisible, ligne {n} : {l}",
                n = n + 1,
                l = line.to_string()
            )
        };
        match f[0] {
            "plan" => {
                let v: u32 = f
                    .get(1)
                    .and_then(|v| v.trim().parse().ok())
                    .ok_or_else(bad)?;
                if v != FORMAT {
                    return Err(crate::tr!(
                        "plan d'installation au format {v}, {f} attendu : install.sh et hyprdesk de versions différentes",
                        v = v,
                        f = FORMAT
                    ));
                }
                version = Some(v);
            }
            "choice" => {
                if f.len() < 8 {
                    return Err(bad());
                }
                plan.choices.push(Choice {
                    id: f[1].to_string(),
                    kind: kind(f[2]).ok_or_else(bad)?,
                    state: state(f[3]).ok_or_else(bad)?,
                    value: f[4].to_string(),
                    arg: f[5].to_string(),
                    label: f[6].to_string(),
                    detail: f[7].to_string(),
                    options: Vec::new(),
                });
            }
            "option" => {
                if f.len() < 6 {
                    return Err(bad());
                }
                let o = Opt {
                    value: f[2].to_string(),
                    state: state(f[3]).ok_or_else(bad)?,
                    label: f[4].to_string(),
                    detail: f[5].to_string(),
                };
                plan.choices
                    .iter_mut()
                    .rev()
                    .find(|c| c.id == f[1])
                    .ok_or_else(bad)?
                    .options
                    .push(o);
            }
            "step" => {
                if f.len() < 4 {
                    return Err(bad());
                }
                plan.steps.push(Step {
                    id: f[1].to_string(),
                    icon: f[2].to_string(),
                    label: f[3].to_string(),
                });
            }
            _ => {}
        }
    }
    if version.is_none() {
        return Err(
            crate::tr!("plan d'installation sans ligne « plan » : install.sh trop ancien")
                .to_string(),
        );
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = "plan\t1\n\
choice\tmode\tenum\tinconnu\tfull\t--mode\tMode\t\n";

    fn sample() -> String {
        [
            "plan\t1",
            "choice\tmode\tenum\toffered\tfull\t--mode\tMode d'installation\tchangeable",
            "option\tmode\tfull\tunavailable\tBureau complet\tgreetd absent",
            "option\tmode\thyprland\toffered\tDans Hyprland\tsession gardée",
            "choice\tkeyboard\ttext\toffered\tfr:azerty\t--keyboard\tClavier\t",
            "option\tkeyboard\tfr\toffered\tFrançais (AZERTY)\t",
            "choice\tlyra\tbool\tkept\t1\t--lyra|--no-lyra\tLYRA\tdéjà installée",
            "choice\tdeps\tbool\toffered\t1\t|--no-deps\tPrérequis\t",
            "choice\thyprpaper\tbool\toffered\t0\t--remove-hyprpaper|\thyprpaper\t",
            "futur\tquelque chose",
            "step\tpreflight\t🔎\tContrôles préalables",
            "step\tgreeter\t🚪\tÉcran de connexion",
        ]
        .join("\n")
    }

    #[test]
    fn mode_aller_retour() {
        for m in Mode::ALL {
            assert_eq!(Mode::parse(m.id()), Some(m));
        }
        assert_eq!(Mode::parse(" Full "), Some(Mode::Full));
        assert_eq!(Mode::parse("complet"), None);
        assert!(valid(""));
        assert!(valid("hyprland"));
        assert!(!valid("gnome"));
        assert_eq!(retained(""), None);
        assert_eq!(retained("full"), Some(Mode::Full));
    }

    #[test]
    fn lit_le_plan() {
        let p = parse(&sample()).unwrap();
        assert_eq!(p.choices.len(), 5);
        let mode = p.choice("mode").unwrap();
        assert_eq!(mode.kind, Kind::Enum);
        assert_eq!(mode.options.len(), 2);
        assert_eq!(mode.options[0].state, State::Unavailable);
        assert_eq!(mode.options[0].detail, "greetd absent");
        assert_eq!(p.choice("lyra").unwrap().state, State::Kept);
        assert_eq!(
            p.choice("keyboard").unwrap().options[0].label,
            "Français (AZERTY)"
        );
        assert_eq!(p.steps.len(), 2);
        assert_eq!(p.steps[1].icon, "🚪");
        assert_eq!(p.steps[1].label, "Écran de connexion");
    }

    #[test]
    fn refuse_un_plan_mal_forme() {
        assert!(parse(PLAN).is_err(), "état inconnu");
        assert!(
            parse("choice\tmode\tenum\toffered\tfull\t--mode\tMode\t").is_err(),
            "sans ligne plan"
        );
        assert!(parse("plan\t2\n").unwrap_err().contains("format 2"));
        assert!(
            parse("plan\t1\noption\tmode\tfull\toffered\tx\t").is_err(),
            "option sans choix"
        );
        assert!(
            parse("plan\t1\nchoice\tmode\tenum").is_err(),
            "champs manquants"
        );
    }

    #[test]
    fn reponses_en_options() {
        let p = parse(&sample()).unwrap();
        // Défauts : mode « full » refusé (option indisponible).
        assert!(p.args(&[]).unwrap_err().contains("mode"));
        let a = p
            .args(&[("mode", "hyprland"), ("deps", "0"), ("hyprpaper", "1")])
            .unwrap();
        assert_eq!(
            a,
            [
                "--mode",
                "hyprland",
                "--keyboard",
                "fr:azerty",
                "--no-deps",
                "--remove-hyprpaper"
            ]
        );
        // Un choix déjà en place (LYRA) ne donne rien ; oui sans option : rien.
        let a = p.args(&[("mode", "hyprland"), ("lyra", "0")]).unwrap();
        assert_eq!(a, ["--mode", "hyprland", "--keyboard", "fr:azerty"]);
        // Réponses refusées.
        assert!(
            p.args(&[("mode", "hyprland"), ("keyboard", "fr azerty")])
                .is_err()
        );
        assert!(p.args(&[("mode", "hyprland"), ("deps", "oui")]).is_err());
        assert!(p.args(&[("inconnu", "1")]).is_err());
    }

    #[test]
    fn meme_format_que_le_script() {
        let s = include_str!("../scripts/install-plan.sh");
        let line = format!("PLAN_FORMAT={FORMAT}");
        assert!(
            s.lines().any(|l| l.trim() == line),
            "{line} dans install-plan.sh"
        );
    }
}
