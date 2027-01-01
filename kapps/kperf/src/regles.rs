//! Règles de HyprPerf (MLG-526) : une scope par application lancée par
//! hyprdesk, affectation programme → groupe, et les interrupteurs de ce que
//! le démon hyprdesk fait seul (MLG-528).
//!
//! Hyprland lance tout dans le cgroup de la session. Le levier est au
//! lancement : hyprdesk enveloppe la commande, qui se place dans
//! `app-hyprdesk-<programme>-<n>.scope` avant de devenir le programme — par
//! `systemd-run --user --scope` là où systemd tient les cgroups, par quelques
//! mots de shell ailleurs ([`crate::natif::ligne`]). La scope va sous `app.slice`, ou sous le groupe
//! de la règle. Les réglages vivent dans `~/.config/hyprperf/config.json`,
//! lus par HyprPerf (onglet Règles) et par hyprdesk.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Une règle : un programme (nom de l'exécutable, ou identifiant .desktop)
/// lancé dans un groupe (slice).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Regle {
    pub programme: String,
    pub groupe: String,
}

/// Réglages de HyprPerf.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Une scope par application lancée par hyprdesk (Lanceur, Dock, bureau,
    /// Panorama, `hyprdesk launch`).
    pub scopes: bool,
    /// Coup de pouce au premier plan : la scope de la fenêtre active passe à
    /// `CPUWeight=300` pour la session, la précédente revient (MLG-528).
    pub premier_plan: bool,
    /// Mise en sommeil : une application sans fenêtre visible depuis
    /// `sommeil_minutes` et qui calcule passe en `CPUWeight=10`.
    pub sommeil: bool,
    pub sommeil_minutes: u32,
    /// Alerte d'emballement : une application au-delà de
    /// `emballement_coeurs` pendant `emballement_minutes`, hors premier plan.
    pub emballement: bool,
    pub emballement_coeurs: f32,
    pub emballement_minutes: u32,
    /// Programmes dont l'emballement ne s'annonce plus (« Ignorer »).
    pub emballement_ignores: Vec<String>,
    /// Protection de la session : mémoire protégée pour le bureau.
    pub protection: bool,
    /// Économie d'énergie : en profil « économie », les groupes
    /// Arrière-plan sont plafonnés à un cœur.
    pub economie: bool,
    /// Historique de 24 h relevé par le démon hyprdesk (MLG-529).
    pub historique: bool,
    pub regles: Vec<Regle>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            scopes: true,
            premier_plan: true,
            sommeil: false,
            sommeil_minutes: 30,
            emballement: true,
            emballement_coeurs: 2.0,
            emballement_minutes: 5,
            emballement_ignores: Vec::new(),
            protection: true,
            economie: true,
            historique: true,
            regles: Vec::new(),
        }
    }
}

/// Dossier de HyprPerf (`~/.config/hyprperf`).
pub fn dossier() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("hyprperf"))
}

/// `~/.config/hyprperf/config.json`.
pub fn chemin() -> Option<PathBuf> {
    Some(dossier()?.join("config.json"))
}

impl Config {
    /// Réglages lus ; absents ou illisibles : ceux par défaut.
    pub fn lire() -> Config {
        chemin()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Écrit les réglages (fichier remplacé d'un bloc).
    pub fn ecrire(&self) -> Result<(), String> {
        let p = chemin().ok_or("HOME inconnu")?;
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{} : {e}", d.display()))?;
        }
        let tmp = p.with_extension("json.tmp");
        let s = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, s + "\n").map_err(|e| format!("{} : {e}", tmp.display()))?;
        std::fs::rename(&tmp, &p).map_err(|e| format!("{} : {e}", p.display()))
    }

    /// Groupe d'un programme (nom de l'exécutable ou identifiant .desktop),
    /// sans tenir compte de la casse.
    pub fn groupe_de(&self, programmes: &[&str]) -> Option<&str> {
        self.regles
            .iter()
            .find(|r| {
                programmes
                    .iter()
                    .any(|p| !p.is_empty() && r.programme.eq_ignore_ascii_case(p))
            })
            .map(|r| r.groupe.as_str())
    }

    /// Ajoute ou remplace la règle d'un programme.
    pub fn poser_regle(&mut self, programme: &str, groupe: &str) {
        let programme = programme.trim();
        if programme.is_empty() || groupe.trim().is_empty() {
            return;
        }
        self.regles
            .retain(|r| !r.programme.eq_ignore_ascii_case(programme));
        self.regles.push(Regle {
            programme: programme.to_string(),
            groupe: groupe.trim().to_string(),
        });
    }
}

/// Nom de groupe tel que l'écrit la personne (`compilation`,
/// `hyprperf_compilation`, `claude.slice`) → unité de slice.
pub fn unite_de_groupe(nom: &str) -> String {
    let n = nom.trim();
    if n.ends_with(".slice") {
        return n.to_string();
    }
    let existe = |u: &str| {
        let g = std::path::Path::new(crate::cgroup::RACINE).join(crate::cgroup::gestionnaire());
        crate::cgroup::dossier_unites().is_some_and(|d| d.join(u).is_file())
            || g.join(u).is_dir()
            || g.join("app.slice").join(u).is_dir()
    };
    let direct = format!("{n}.slice");
    if existe(&direct) {
        return direct;
    }
    if let Some(h) = crate::cgroup::unite_groupe(n)
        && existe(&h)
    {
        return h;
    }
    direct
}

/// Programme d'une commande : premier mot hors `env` et affectations
/// `VAR=…`, sans chemin ; `flatpak run <id>` donne l'identifiant.
pub fn programme(commande: &str) -> String {
    let mots: Vec<&str> = commande
        .split_whitespace()
        .filter(|m| !m.starts_with("export"))
        .collect();
    let mut it = mots
        .iter()
        .map(|m| m.trim_matches(|c| c == '"' || c == '\''))
        .skip_while(|m| {
            *m == "env" || (m.contains('=') && !m.starts_with('/')) || m.ends_with(';')
        });
    let premier = it.next().unwrap_or_default();
    let nom = premier.rsplit('/').next().unwrap_or(premier);
    if nom == "flatpak" {
        let reste: Vec<&str> = it.collect();
        if let Some(i) = reste.iter().position(|m| *m == "run") {
            return reste[i + 1..]
                .iter()
                .find(|m| !m.starts_with('-'))
                .map(|m| m.to_string())
                .unwrap_or_else(|| nom.to_string());
        }
    }
    nom.to_string()
}

/// Morceau de nom d'unité : `[a-zA-Z0-9_.-]`, le reste devient `_`.
fn morceau(s: &str) -> String {
    let m: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if m.is_empty() { "app".into() } else { m }
}

/// Nom de la scope d'un programme, sans son suffixe ; `n` la rend unique.
pub(crate) fn nom_scope(programme: &str, n: u64) -> String {
    let p = programme.rsplit('/').next().unwrap_or(programme);
    format!("app-hyprdesk-{}-{n}", morceau(p))
}

/// Programmes que hyprdesk lance pour lui-même, ou déjà placés : jamais
/// enveloppés.
fn deja_place(prog: &str) -> bool {
    prog.starts_with("hyprdesk")
        || prog.starts_with("kinesis")
        || prog.starts_with("hyprlock")
        || matches!(
            prog,
            "systemd-run" | "uwsm" | "app2unit" | "hyprctl" | "notify-send" | "xdg-open" | ""
        )
}

/// La commande enveloppée dans une scope (et le groupe de sa règle) ;
/// `None` : lancée telle quelle (interrupteur coupé, programme de hyprdesk).
/// `id` : identifiant .desktop s'il est connu ; `n` : rend le nom unique.
/// `session` : la session déléguée à HyprPerf ; `None` : systemd place.
pub fn envelopper(
    cfg: &Config,
    session: Option<&str>,
    commande: &str,
    id: Option<&str>,
    n: u64,
) -> Option<String> {
    if !cfg.scopes {
        return None;
    }
    let prog = programme(commande);
    if deja_place(&prog) {
        return None;
    }
    let id = id
        .map(|i| i.trim_end_matches(".desktop"))
        .unwrap_or_default();
    let nom = if id.is_empty() { prog.as_str() } else { id };
    let scope = nom_scope(nom, n);
    let groupe = cfg.groupe_de(&[&prog, id]).map(unite_de_groupe);
    if let Some(s) = session {
        return Some(crate::natif::ligne(s, groupe.as_deref(), &scope, commande));
    }
    let mut cmd = format!("systemd-run --user --scope --quiet --collect --unit={scope}");
    if let Some(g) = groupe {
        cmd.push_str(" --slice=");
        cmd.push_str(&crate::sh_quote(&g));
    }
    cmd.push_str(" -- sh -c ");
    cmd.push_str(&crate::sh_quote(commande));
    Some(cmd)
}

/// Le gestionnaire de la personne répond (bus de session de systemd) et
/// `systemd-run` est là : sinon rien n'est enveloppé, l'application part
/// quand même.
fn systemd_run_possible() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        let bus = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .is_some_and(|r| r.join("systemd/private").exists() || r.join("bus").exists());
        let run = std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("systemd-run").is_file()));
        bus && run
    })
}

/// Pour hyprdesk : la commande à lancer pour une application — enveloppée
/// si les réglages et la machine le permettent, sinon telle quelle.
pub fn commande_de_lancement(commande: &str, id: Option<&str>) -> String {
    use crate::cgroup::{Moteur, moteur};
    let session = match moteur() {
        Moteur::Systemd if !systemd_run_possible() => return commande.to_string(),
        Moteur::Systemd => None,
        Moteur::Natif => match crate::natif::base() {
            None => return commande.to_string(),
            b => b,
        },
    };
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or_default();
    envelopper(&Config::lire(), session.as_deref(), commande, id, n)
        .unwrap_or_else(|| commande.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programme_lu() {
        assert_eq!(programme("firefox %u"), "firefox");
        assert_eq!(programme("/usr/bin/code --new-window"), "code");
        assert_eq!(programme("env GDK_BACKEND=x11 FOO=1 steam"), "steam");
        assert_eq!(programme("export A=1 B=2; kitty -e htop"), "kitty");
        assert_eq!(
            programme("flatpak run --branch=stable org.gimp.GIMP"),
            "org.gimp.GIMP"
        );
        assert_eq!(programme(""), "");
    }

    #[test]
    fn enveloppe_et_regles() {
        let mut cfg = Config::default();
        cfg.poser_regle("cargo", "hyprperf_compilation.slice");
        cfg.poser_regle("Brave", "hyprperf_navigateur.slice");
        let c = envelopper(
            &cfg,
            None,
            "firefox %u",
            Some("org.mozilla.firefox.desktop"),
            7,
        )
        .unwrap();
        assert_eq!(
            c,
            "systemd-run --user --scope --quiet --collect --unit=app-hyprdesk-org.mozilla.firefox-7 -- sh -c 'firefox %u'"
        );
        let c = envelopper(&cfg, None, "brave --incognito", None, 1).unwrap();
        assert!(c.contains("--slice=hyprperf_navigateur.slice"), "{c}");
        assert!(c.contains("--unit=app-hyprdesk-brave-1 "), "{c}");
        // Une règle remplace la précédente du même programme.
        cfg.poser_regle("brave", "claude.slice");
        assert_eq!(cfg.regles.len(), 2);
        assert_eq!(cfg.groupe_de(&["BRAVE"]), Some("claude.slice"));
        // Les programmes de hyprdesk ne sont jamais enveloppés.
        assert!(envelopper(&cfg, None, "hyprdesk lock", None, 1).is_none());
        assert!(envelopper(&cfg, None, "systemd-run --user -- foo", None, 1).is_none());
        // Apostrophes : la commande reste une seule chaîne pour sh -c.
        let c = envelopper(&cfg, None, "sh -c 'echo a'", None, 2).unwrap();
        assert!(c.ends_with(r#"-- sh -c 'sh -c '\''echo a'\'''"#), "{c}");
        // Sans systemd : la même scope, sans rien d'autre que sh.
        let c = envelopper(&cfg, Some("1"), "firefox %u", None, 7).unwrap();
        assert!(!c.contains("systemd"), "{c}");
        assert!(
            c.ends_with("/sys/fs/cgroup/1/app.slice/app-hyprdesk-firefox-7.scope 'firefox %u'"),
            "{c}"
        );
        cfg.scopes = false;
        assert!(envelopper(&cfg, None, "firefox", None, 1).is_none());
    }

    #[test]
    fn config_partielle_lue() {
        let c: Config = serde_json::from_str(r#"{"sommeil": true}"#).unwrap();
        assert!(c.sommeil && c.scopes && c.emballement);
        assert_eq!(c.emballement_minutes, 5);
    }
}
