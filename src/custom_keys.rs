//! Raccourcis personnels (MLG-445) : ceux que l'on ajoute soi-même dans
//! Réglages → Raccourcis, ou par `hyprdesk config set keys.custom.<combinaison>`.
//! Chacun ouvre une application, lance une commande, ouvre un fichier, un
//! dossier ou une adresse, ou fait une action de hyprdesk.
//!
//! Ils sont tenus dans la configuration de hyprdesk (`keys.custom` de
//! settings.lua) et posés par hyprdesk avec ses autres raccourcis
//! (`hypr::build_keys_lua`), hors plein bureau comme bureau affiché :
//! hyprland.lua n'est jamais touché. Les conflits passent par l'analyse
//! commune (`keymap::analyse`).

use crate::config::Keys;

/// Ce que fait un raccourci personnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// Ouvrir une application (identifiant de son entrée `.desktop`).
    #[default]
    App,
    /// Lancer une commande (`sh -c`).
    Command,
    /// Ouvrir un fichier, un dossier ou une adresse (`xdg-open`).
    Open,
    /// Une action de hyprdesk (`ACTIONS`).
    Hyprdesk,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::App, Kind::Command, Kind::Open, Kind::Hyprdesk];

    /// Nom du champ dans settings.lua, et premier mot de la valeur en ligne
    /// de commande.
    pub fn word(self) -> &'static str {
        match self {
            Kind::App => "app",
            Kind::Command => "command",
            Kind::Open => "open",
            Kind::Hyprdesk => "hyprdesk",
        }
    }

    /// Le mot d'une sorte, en anglais ou en français.
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s.trim().to_lowercase().as_str() {
            "app" | "application" => Kind::App,
            "command" | "commande" | "cmd" | "exec" => Kind::Command,
            "open" | "ouvrir" | "file" | "fichier" | "url" => Kind::Open,
            "hyprdesk" | "action" => Kind::Hyprdesk,
            _ => return None,
        })
    }

    /// Libellé, en français : traduit à l'affichage.
    pub fn label(self) -> &'static str {
        match self {
            Kind::App => "Ouvrir une application",
            Kind::Command => "Lancer une commande",
            Kind::Open => "Ouvrir un fichier, un dossier ou une adresse",
            Kind::Hyprdesk => "Action de hyprdesk",
        }
    }
}

/// Une action de hyprdesk qu'un raccourci personnel peut faire : la commande
/// passée au binaire (`hyprdesk <args>`) et son libellé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    pub args: &'static str,
    pub label: &'static str,
}

/// Les actions de hyprdesk proposées. Le Coup d'œil n'y est pas : il lui
/// faut un fichier (Espace dans le dialogue de fichiers et HyprFiles).
pub const ACTIONS: &[Action] = &[
    Action {
        args: "show",
        label: "Bureau complet (full-desktop)",
    },
    Action {
        args: "launcher-only",
        label: "Lanceur seul (launcher-only)",
    },
    Action {
        args: "hide",
        label: "Masquer le bureau (no-desktop)",
    },
    Action {
        args: "cycle",
        label: "Changer de mode",
    },
    Action {
        args: "search",
        label: "Lanceur d'applications",
    },
    Action {
        args: "expose",
        label: "Exposé : les fenêtres de l'espace",
    },
    Action {
        args: "expose all",
        label: "Exposé : les fenêtres de tous les espaces",
    },
    Action {
        args: "overview",
        label: "Vue d'ensemble des fenêtres",
    },
    Action {
        args: "files",
        label: "Ouvrir les fichiers (HyprFiles)",
    },
    Action {
        args: "find",
        label: "Rechercher des fichiers",
    },
    Action {
        args: "characters",
        label: "Emoji et symboles",
    },
    Action {
        args: "clipboard",
        label: "Historique du presse-papiers",
    },
    Action {
        args: "capture zone",
        label: "Capture d'une zone",
    },
    Action {
        args: "capture fenetre",
        label: "Capture d'une fenêtre",
    },
    Action {
        args: "capture ecran",
        label: "Capture de l'écran",
    },
    Action {
        args: "capture texte",
        label: "Capture du texte (OCR)",
    },
    Action {
        args: "capture enregistrer",
        label: "Enregistrer l'écran",
    },
    Action {
        args: "panorama",
        label: "Panorama",
    },
    Action {
        args: "toggle-settings",
        label: "Ouvrir les réglages",
    },
    Action {
        args: "assistant",
        label: "Ouvrir LYRA (assistant IA)",
    },
    Action {
        args: "force-quit",
        label: "Forcer une application à quitter",
    },
    Action {
        args: "lock",
        label: "Verrouiller la session",
    },
];

/// L'action de hyprdesk de ces arguments (`expose all`).
pub fn action(args: &str) -> Option<&'static Action> {
    let args = args.split_whitespace().collect::<Vec<_>>().join(" ");
    ACTIONS.iter().find(|a| a.args == args)
}

/// Marque de la description Hyprland d'un raccourci personnel
/// (« hyprdesk : personnel · … ») : la liste des Réglages le reconnaît.
pub const MARK: &str = "personnel · ";

/// Libellé d'un raccourci personnel en doublon d'un autre (conflits).
pub const LABEL: &str = "Raccourci personnel";

/// Un raccourci personnel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Custom {
    pub combo: String,
    pub kind: Kind,
    /// Identifiant d'application, commande, chemin ou adresse, arguments
    /// d'une action de hyprdesk.
    pub target: String,
    /// Désactivé : gardé dans la configuration, posé nulle part.
    pub off: bool,
}

/// `~/x` → `<home>/x`.
fn expand_home(p: &str, home: &str) -> String {
    match p.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
        _ => p.to_string(),
    }
}

/// Adresse (`https://…`, `mailto:…`) plutôt qu'un chemin.
fn is_address(t: &str) -> bool {
    t.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    })
}

impl Custom {
    pub fn new(combo: &str, kind: Kind, target: &str) -> Self {
        Custom {
            combo: combo.trim().to_string(),
            kind,
            target: target.trim().to_string(),
            off: false,
        }
    }

    /// Lisible : combinaison reconnue, cible donnée, action connue.
    pub fn check(&self) -> Result<(), String> {
        if crate::hypr::parse_combo(&self.combo).is_none() {
            return Err(crate::tr!(
                "raccourci « {s} » illisible (ex. \"SUPER + SHIFT + D\")",
                s = self.combo.as_str()
            ));
        }
        if self.target.trim().is_empty() {
            return Err(match self.kind {
                Kind::App => crate::i18n::tr("choisissez une application"),
                Kind::Command => crate::i18n::tr("écrivez la commande à lancer"),
                Kind::Open => crate::i18n::tr("écrivez un chemin ou une adresse"),
                Kind::Hyprdesk => crate::i18n::tr("choisissez une action de hyprdesk"),
            }
            .to_string());
        }
        if self.kind == Kind::Hyprdesk && action(&self.target).is_none() {
            return Err(crate::tr!(
                "action de hyprdesk « {a} » inconnue ({p0})",
                a = self.target.as_str(),
                p0 = ACTIONS
                    .iter()
                    .map(|a| a.args)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if self.target.contains('\n') {
            return Err(crate::i18n::tr("une seule ligne, sans retour à la ligne").to_string());
        }
        Ok(())
    }

    /// La commande que la touche lance (`sh -c`), `exe` étant le binaire de
    /// hyprdesk et `home` le dossier personnel.
    pub fn shell(&self, exe: &str, home: &str) -> String {
        let q = crate::launch::sh_quote;
        let t = self.target.trim();
        match self.kind {
            // Lue à l'appui : l'entrée `.desktop` peut changer (mise à jour).
            Kind::App => format!("{} launch {}", q(exe), q(t)),
            Kind::Command => t.to_string(),
            Kind::Open if is_address(t) => format!("xdg-open {}", q(t)),
            Kind::Open => format!("xdg-open {}", q(&expand_home(t, home))),
            Kind::Hyprdesk => format!("{} {}", q(exe), action(t).map_or(t, |a| a.args)),
        }
    }

    /// Ce que fait le raccourci, pour la liste (traduit) ; `app` : le nom de
    /// l'application, s'il est connu.
    pub fn what(&self, app: Option<&str>) -> String {
        let t = self.target.trim();
        match self.kind {
            Kind::App => crate::tr!("Ouvrir {a}", a = app.unwrap_or(t)),
            Kind::Command => crate::tr!("Commande : {c}", c = t),
            Kind::Open => crate::tr!("Ouvrir {p}", p = t),
            Kind::Hyprdesk => action(t)
                .map(|a| crate::i18n::tr(a.label).to_string())
                .unwrap_or_else(|| t.to_string()),
        }
    }

    /// Description du raccourci dans Hyprland (`hyprctl binds`), en français
    /// comme celles des autres raccourcis de hyprdesk.
    pub fn description(&self) -> String {
        let t = self.target.trim();
        let what = match self.kind {
            Kind::App => format!("ouvrir {t}"),
            Kind::Command => format!("commande {t}"),
            Kind::Open => format!("ouvrir {t}"),
            Kind::Hyprdesk => action(t).map_or(t, |a| a.label).to_lowercase(),
        };
        format!("{MARK}{what}")
    }

    /// Valeur en ligne de commande : `app firefox`, `command kitty -e htop`.
    pub fn value(&self) -> String {
        let v = format!("{} {}", self.kind.word(), self.target.trim());
        if self.off { format!("{v} (off)") } else { v }
    }

    /// Champ Lua de settings.lua : `{ combo = "SUPER + T", app = "firefox" }`.
    pub fn to_lua(&self, q: impl Fn(&str) -> String) -> String {
        let off = if self.off { ", off = true" } else { "" };
        format!(
            "{{ combo = {}, {} = {}{off} }}",
            q(&self.combo),
            self.kind.word(),
            q(&self.target)
        )
    }
}

/// Lit `app firefox`, `command kitty -e htop`, `open ~/Documents`,
/// `hyprdesk expose all` pour la combinaison `combo`.
pub fn parse_value(combo: &str, v: &str) -> Result<Custom, String> {
    let v = v.trim();
    let (word, target) = v.split_once(char::is_whitespace).unwrap_or((v, ""));
    let kind = Kind::parse(word).ok_or_else(|| {
        crate::tr!(
            "« {w} » : app, command, open ou hyprdesk attendu, puis la cible (ex. app firefox)",
            w = word
        )
    })?;
    let c = Custom::new(combo, kind, target);
    c.check()?;
    Ok(c)
}

/// Combinaison dans un nom de clé : `SUPER + SHIFT + T` → `SUPER+SHIFT+T`.
pub fn slug(combo: &str) -> String {
    combo.split_whitespace().collect()
}

/// … et retour : `SUPER+SHIFT+T` → `SUPER + SHIFT + T`.
pub fn unslug(s: &str) -> String {
    s.split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" + ")
}

fn same(a: &str, b: &str) -> bool {
    match (crate::hypr::parse_combo(a), crate::hypr::parse_combo(b)) {
        (Some(x), Some(y)) => crate::binds_file::same_combo(&x, &y),
        _ => false,
    }
}

/// Le raccourci personnel de cette combinaison.
pub fn find(list: &[Custom], combo: &str) -> Option<usize> {
    list.iter().position(|c| same(&c.combo, combo))
}

/// Qui, parmi les raccourcis de hyprdesk et les autres raccourcis
/// personnels (`except` mis à part), tient déjà `combo` : son libellé
/// traduit. Les raccourcis de Hyprland se voient dans le relevé.
pub fn holder(keys: &Keys, combo: &str, except: Option<usize>) -> Option<String> {
    if let Some(a) = crate::keymap::actions(keys)
        .into_iter()
        .find(|a| same(&a.combo, combo))
    {
        return Some(crate::i18n::tr(a.label).to_string());
    }
    keys.custom
        .iter()
        .enumerate()
        .find(|(i, c)| Some(*i) != except && !c.off && same(&c.combo, combo))
        .map(|(_, c)| crate::tr!("{l} : {w}", l = crate::i18n::tr(LABEL), w = c.what(None)))
}

/// Ajoute `c`, ou remplace le raccourci personnel `at`.
pub fn upsert(list: &[Custom], c: Custom, at: Option<usize>) -> Vec<Custom> {
    let mut out = list.to_vec();
    match at.filter(|i| *i < out.len()) {
        Some(i) => out[i] = c,
        None => out.push(c),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valeurs() {
        let c = parse_value("SUPER + T", "app firefox").unwrap();
        assert_eq!((c.kind, c.target.as_str()), (Kind::App, "firefox"));
        assert_eq!(c.value(), "app firefox");
        let c = parse_value("SUPER + H", "commande kitty -e htop").unwrap();
        assert_eq!(
            (c.kind, c.target.as_str()),
            (Kind::Command, "kitty -e htop")
        );
        let c = parse_value("SUPER + ALT + E", "hyprdesk expose   all").unwrap();
        assert_eq!(c.kind, Kind::Hyprdesk);
        assert!(c.check().is_ok());
        assert!(parse_value("SUPER + T", "app").is_err());
        assert!(parse_value("SUPER + T", "lancer firefox").is_err());
        assert!(parse_value("SUPER + T", "hyprdesk voler").is_err());
        assert!(parse_value("", "app firefox").is_err());
        let mut c = parse_value("SUPER + T", "open ~/Documents").unwrap();
        c.off = true;
        assert_eq!(c.value(), "open ~/Documents (off)");
    }

    #[test]
    fn commandes() {
        let exe = "/usr/bin/hyprdesk";
        let home = "/home/j";
        let c = Custom::new("SUPER + T", Kind::App, "org.mozilla.firefox");
        assert_eq!(
            c.shell(exe, home),
            "'/usr/bin/hyprdesk' launch 'org.mozilla.firefox'"
        );
        let c = Custom::new("SUPER + H", Kind::Command, "kitty -e htop");
        assert_eq!(c.shell(exe, home), "kitty -e htop");
        let c = Custom::new("SUPER + N", Kind::Open, "~/Notes d'été");
        assert_eq!(c.shell(exe, home), r"xdg-open '/home/j/Notes d'\''été'");
        let c = Custom::new("SUPER + W", Kind::Open, "https://le-lab.net/a b");
        assert_eq!(c.shell(exe, home), "xdg-open 'https://le-lab.net/a b'");
        // Un ~ au milieu d'un nom reste tel quel.
        let c = Custom::new("SUPER + W", Kind::Open, "~truc/x");
        assert_eq!(c.shell(exe, home), "xdg-open '~truc/x'");
        let c = Custom::new("SUPER + X", Kind::Hyprdesk, "capture zone");
        assert_eq!(c.shell(exe, home), "'/usr/bin/hyprdesk' capture zone");
        assert!(c.description().starts_with(MARK), "{}", c.description());
    }

    #[test]
    fn actions_de_hyprdesk_reconnues() {
        // Chaque action se lit comme une commande de hyprdesk.
        for a in ACTIONS {
            let words: Vec<String> = a.args.split(' ').map(str::to_string).collect();
            let known = crate::control::Command::parse(a.args).is_some()
                || crate::capture::parse(&words[1..]).is_ok() && words[0] == "capture"
                || a.args == "lock";
            assert!(known, "{}", a.args);
        }
        let missing = crate::i18n::untranslated(
            "custom_keys",
            ACTIONS
                .iter()
                .map(|a| a.label)
                .chain(Kind::ALL.iter().map(|k| k.label()))
                .chain([LABEL]),
        );
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn noms_de_cles() {
        assert_eq!(slug("SUPER + SHIFT + T"), "SUPER+SHIFT+T");
        assert_eq!(unslug("SUPER+SHIFT+T"), "SUPER + SHIFT + T");
        assert_eq!(
            unslug(&slug("CTRL + ALT + code:10")),
            "CTRL + ALT + code:10"
        );
    }

    #[test]
    fn conflits() {
        let mut k = Keys::default();
        // SUPER + E : les fichiers de hyprdesk.
        assert!(holder(&k, "SUPER + E", None).is_some());
        assert!(holder(&k, "SUPER + T", None).is_none());
        k.custom = vec![Custom::new("SUPER + T", Kind::App, "firefox")];
        assert!(holder(&k, "SUPER + t", None).is_some());
        // Le raccourci que l'on modifie ne se gêne pas lui-même.
        assert!(holder(&k, "SUPER + T", Some(0)).is_none());
        // Désactivé : la combinaison est libre.
        k.custom[0].off = true;
        assert!(holder(&k, "SUPER + T", None).is_none());
        assert_eq!(find(&k.custom, "SUPER + t"), Some(0));
        let l = upsert(&k.custom, Custom::new("SUPER + Y", Kind::App, "a"), Some(0));
        assert_eq!((l.len(), l[0].combo.as_str()), (1, "SUPER + Y"));
        let l = upsert(&l, Custom::new("SUPER + U", Kind::App, "b"), None);
        assert_eq!(l.len(), 2);
    }

    #[test]
    fn lua() {
        let q = |s: &str| format!("{s:?}");
        let mut c = Custom::new("SUPER + T", Kind::Command, "kitty -e \"htop\"");
        assert_eq!(
            c.to_lua(q),
            r#"{ combo = "SUPER + T", command = "kitty -e \"htop\"" }"#
        );
        c.off = true;
        assert!(c.to_lua(q).ends_with(", off = true }"));
    }
}
