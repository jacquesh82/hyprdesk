//! Le setup rend l'agent polkit à hyprdesk (MLG-703).
//!
//! polkit n'accepte qu'un agent par session : le premier inscrit la tient,
//! et celui de hyprdesk (`hyprdesk-polkit`) reste « occupé » à réessayer.
//! Un autre agent peut être lancé de trois façons, que `hyprdesk
//! polkit-take` relève et coupe :
//!
//! - une ligne `hl.exec_cmd(…)` d'un bloc `hl.on("hyprland.start", …)`, dans
//!   hyprland.lua ou dans un fichier qu'il charge par `require` (le ménage
//!   ne lisait que hyprland.lua : `ui/startup.lua` d'un outil tiers lui
//!   échappait) — mise en commentaire, « géré par hyprdesk » en fin de
//!   ligne, que la désinstallation sait remettre ;
//! - un service `systemd --user` activé (hyprpolkitagent.service…) —
//!   désactivé, ou masqué s'il est activé pour tous les comptes ;
//! - le processus en cours — arrêté, seulement quand l'agent de hyprdesk
//!   tourne et attend la place : il la prend dans les secondes qui suivent.
//!
//! Ce qui est coupé est noté dans `$XDG_STATE_HOME/hyprdesk/polkit-take`
//! (une ligne `file <chemin>` ou `unit <nom> disabled|masked`), que
//! `scripts/uninstall.sh` relit pour tout remettre.

use std::path::{Path, PathBuf};

use crate::takeover::POLKIT_AGENTS;

/// Note laissée en fin de ligne mise en commentaire (la désinstallation
/// remet les lignes « géré par hyprdesk »).
pub const NOTE: &str = "géré par hyprdesk (agent polkit)";

/// Ligne qui lance un autre agent.
#[derive(Debug, Clone, PartialEq)]
pub struct StartLine {
    /// Fichier, relatif au dossier de hyprland.lua (`ui/startup.lua`).
    pub file: String,
    /// Ligne (0 = première).
    pub line: usize,
    /// Texte de la ligne, tel quel.
    pub text: String,
    /// Agent lancé (`polkit-kde-authentication-agent-1`).
    pub agent: String,
}

/// Comment un service est coupé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitCut {
    /// `systemctl --user disable` : activé pour ce compte.
    Disable,
    /// `systemctl --user mask` : activé pour tous les comptes
    /// (`/etc/systemd/user`), que `disable` ne retire pas.
    Mask,
}

impl UnitCut {
    pub fn word(self) -> &'static str {
        match self {
            UnitCut::Disable => "disabled",
            UnitCut::Mask => "masked",
        }
    }
}

/// Ce qu'il y a à couper.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub lines: Vec<StartLine>,
    /// Services activés qui lancent un agent : (nom, coupe).
    pub units: Vec<(String, UnitCut)>,
    /// Agents en cours : (programme, pid).
    pub running: Vec<(String, u32)>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.units.is_empty() && self.running.is_empty()
    }
}

/// Agent lancé par une commande (`sh -c '…'`, chemins et `.service` compris).
pub fn agent_of(command: &str) -> Option<&'static str> {
    command
        .split(|c: char| c.is_whitespace() || "'\";&|()".contains(c))
        .filter(|w| !w.is_empty())
        .map(|w| w.rsplit('/').next().unwrap_or(w))
        .map(|w| w.strip_suffix(".service").unwrap_or(w))
        .find_map(|w| POLKIT_AGENTS.iter().copied().find(|a| *a == w))
}

/// Fichiers Lua de Hyprland, dans l'ordre de chargement : hyprland.lua puis
/// ce qu'il charge par `require`, de proche en proche (relatifs à `dir`).
pub fn loaded_files(dir: &Path) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut todo: Vec<String> = vec![crate::compositeur::fichier().into()];
    while let Some(file) = todo.pop() {
        if seen.contains(&file) || seen.len() > 64 {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(dir.join(&file)) else {
            continue;
        };
        seen.push(file);
        let mut next: Vec<String> = crate::keymap::requires(&src)
            .iter()
            .filter_map(|m| crate::keymap::module_file(dir, m))
            .filter(|f| !seen.contains(f))
            .collect();
        next.reverse();
        todo.extend(next);
    }
    seen
}

/// Lignes actives de `src` (fichier `file`) qui lancent un autre agent.
pub fn start_lines(file: &str, src: &str) -> Vec<StartLine> {
    let lines: Vec<&str> = src.lines().collect();
    crate::session_start::scan_hyprland(src)
        .into_iter()
        .filter(|it| it.enabled)
        .filter_map(|it| {
            Some(StartLine {
                file: file.to_string(),
                line: it.line,
                text: lines.get(it.line)?.to_string(),
                agent: agent_of(&it.command)?.to_string(),
            })
        })
        .collect()
}

/// Services `systemd --user` décrits par `show` (blocs `Id=` / `ExecStart=` /
/// `UnitFileState=` séparés par une ligne vide) qui lancent un agent et sont
/// activés : la coupe qu'il leur faut. `user_links` : le service est activé
/// par un lien du compte (sinon, par un lien de /etc ou /usr : masqué).
pub fn agent_units(show: &str, user_links: impl Fn(&str) -> bool) -> Vec<(String, UnitCut)> {
    let mut out = Vec::new();
    for block in show.split("\n\n") {
        let field = |k: &str| {
            block
                .lines()
                .find_map(|l| l.strip_prefix(&format!("{k}=")))
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let id = field("Id");
        if id.is_empty()
            || !matches!(
                field("UnitFileState").as_str(),
                "enabled" | "enabled-runtime"
            )
        {
            continue;
        }
        // `{ path=/usr/lib/x/agent ; argv[]=… }` : le programme lancé, ou le nom du service.
        let exec = field("ExecStart");
        let path = exec
            .split("path=")
            .nth(1)
            .and_then(|p| p.split([' ', ';']).next())
            .unwrap_or("");
        if agent_of(path).or_else(|| agent_of(&id)).is_none() {
            continue;
        }
        let cut = if user_links(&id) {
            UnitCut::Disable
        } else {
            UnitCut::Mask
        };
        out.push((id, cut));
    }
    out
}

/// Agents en cours d'après les processus du compte : (programme, pid).
pub fn running_agents(procs: &[(String, u32)]) -> Vec<(String, u32)> {
    procs
        .iter()
        .filter_map(|(comm, pid)| {
            POLKIT_AGENTS
                .iter()
                .find(|a| **a == comm || (comm.len() == 15 && a.starts_with(comm.as_str())))
                .map(|a| (a.to_string(), *pid))
        })
        .collect()
}

/// Dossier de hyprland.lua.
fn hypr_dir(config_path: &Path) -> PathBuf {
    crate::session_start::hyprland_path(config_path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Les services de l'utilisateur, par l'hôte (MLG-626) : seul systemd
/// active des services `--user` qui lanceraient un agent.
fn services() -> Option<&'static dyn hyprdesk_hote::ServiceUtilisateur> {
    let h = hyprdesk_hote::hote();
    (h.id() == "systemd")
        .then(|| h.service_utilisateur())
        .flatten()
}

/// Une demande au gestionnaire de services ; sa sortie standard.
fn appel(args: &[&str]) -> Option<String> {
    let o = services()?
        .appel(args)
        .préparer()
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Le service est activé par un lien du compte (`~/.config/systemd/user`).
fn user_link(id: &str) -> bool {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default()
        .join("systemd/user");
    std::fs::read_dir(&base).is_ok_and(|rd| {
        rd.flatten().any(|e| {
            e.file_name().to_string_lossy().ends_with(".wants") && e.path().join(id).exists()
        })
    })
}

fn units_now() -> Vec<(String, UnitCut)> {
    let Some(list) = appel(&[
        "list-unit-files",
        "--type=service",
        "--state=enabled,enabled-runtime",
        "--no-legend",
        "--plain",
    ]) else {
        return Vec::new();
    };
    let ids: Vec<&str> = list
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|u| u.ends_with(".service") && !u.contains('@'))
        .collect();
    if ids.is_empty() {
        return Vec::new();
    }
    let mut args = vec!["show", "-p", "Id", "-p", "ExecStart", "-p", "UnitFileState"];
    args.extend(ids);
    appel(&args)
        .map(|s| agent_units(&s, user_link))
        .unwrap_or_default()
}

/// Relevé de ce qu'il y a à couper, sans rien modifier.
pub fn plan(config_path: &Path) -> Plan {
    let dir = hypr_dir(config_path);
    let lines = loaded_files(&dir)
        .into_iter()
        .flat_map(|f| {
            let src = std::fs::read_to_string(dir.join(&f)).unwrap_or_default();
            start_lines(&f, &src)
        })
        .collect();
    let procs: Vec<(String, u32)> = crate::procfs::mine()
        .iter()
        .map(|p| (p.comm(), p.pid))
        .collect();
    Plan {
        lines,
        units: units_now(),
        running: running_agents(&procs),
    }
}

/// Fichier où sont notées les coupes, pour la désinstallation.
pub fn record_path() -> PathBuf {
    crate::history::state_dir()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(crate::history::state_dir)
        .join("polkit-take")
}

fn record(entries: &[String]) {
    if entries.is_empty() {
        return;
    }
    let p = record_path();
    let mut have: Vec<String> = std::fs::read_to_string(&p)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    for e in entries {
        if !have.contains(e) {
            have.push(e.clone());
        }
    }
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&p, have.join("\n") + "\n");
}

/// L'agent de hyprdesk tient la session.
pub fn ours_active() -> bool {
    matches!(crate::polkit::state(), crate::polkit::AgentState::Active(_))
}

/// Il tourne et attend la place.
fn ours_waiting() -> bool {
    matches!(crate::polkit::state(), crate::polkit::AgentState::Busy(_))
}

fn describe(p: &Plan) -> Vec<String> {
    let mut out = Vec::new();
    for l in &p.lines {
        out.push(crate::tr!(
            "{file}:{n} lance {agent}",
            file = l.file.clone(),
            n = l.line + 1,
            agent = l.agent.clone()
        ));
    }
    for (u, cut) in &p.units {
        out.push(match cut {
            UnitCut::Disable => crate::tr!("service {u} activé", u = u.clone()),
            UnitCut::Mask => crate::tr!(
                "service {u} activé pour tous les comptes (masqué pour ce compte)",
                u = u.clone()
            ),
        });
    }
    for (a, pid) in &p.running {
        out.push(crate::tr!(
            "{a} en cours (pid {pid})",
            a = a.clone(),
            pid = pid
        ));
    }
    out
}

/// `hyprdesk polkit-take [--dry-run | --check]`. Rend le compte rendu, une
/// ligne par geste ; erreur si l'agent de hyprdesk ne tient pas la session
/// à la fin alors qu'il le pourrait.
pub fn run(config_path: &Path, args: &[String]) -> Result<String, String> {
    if args.iter().any(|a| a == "--check") {
        return if ours_active() {
            Ok(crate::i18n::tr("l'agent polkit de hyprdesk tient la session").to_string())
        } else {
            Err(crate::tr!(
                "l'agent polkit de hyprdesk ne tient pas la session : {s}",
                s = crate::polkit::state().text()
            ))
        };
    }
    let p = plan(config_path);
    if args.iter().any(|a| a == "--dry-run" || a == "-n") {
        if p.is_empty() {
            return Ok(crate::i18n::tr("aucun autre agent polkit : rien à faire").to_string());
        }
        let mut out = vec![
            crate::i18n::tr("ferait, pour laisser la session à l'agent de hyprdesk :").to_string(),
        ];
        out.extend(describe(&p).into_iter().map(|l| format!("  - {l}")));
        return Ok(out.join("\n"));
    }
    let mut done: Vec<String> = Vec::new();
    let mut noted: Vec<String> = Vec::new();
    // 1. Lignes de démarrage : tous les fichiers ensemble, vérifiés par Hyprland.
    if !p.lines.is_empty() {
        let dir = hypr_dir(config_path);
        let fixes: Vec<crate::hyprcheck::Fix> = p
            .lines
            .iter()
            .map(|l| crate::hyprcheck::Fix::CommentIn {
                file: l.file.clone(),
                line: l.line,
                text: l.text.clone(),
                note: NOTE.into(),
            })
            .collect();
        let mut changes = Vec::new();
        let mut files: Vec<&str> = p.lines.iter().map(|l| l.file.as_str()).collect();
        files.dedup();
        for f in files {
            let path = dir.join(f);
            let src = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let (out, n) = crate::hyprcheck::commented(&src, f, &fixes);
            if n > 0 {
                changes.push(crate::hyprwrite::Change {
                    path: path.clone(),
                    content: Some(out),
                });
                noted.push(format!("file {}", path.display()));
            }
        }
        let _reason = crate::history::reason("menage");
        crate::hyprwrite::write_checked(&changes)?;
        for l in &p.lines {
            done.push(crate::tr!(
                "{file}:{n} mise en commentaire ({agent})",
                file = l.file.clone(),
                n = l.line + 1,
                agent = l.agent.clone()
            ));
        }
    }
    // 2. Services : plus relancés à la connexion.
    for (u, cut) in &p.units {
        let verb = match cut {
            UnitCut::Disable => "disable",
            UnitCut::Mask => "mask",
        };
        appel(&[verb, u.as_str()]);
        let state = appel(&["is-enabled", u.as_str()]).unwrap_or_default();
        if state.trim().starts_with("enabled") {
            return Err(crate::tr!(
                "{u} reste activé (systemctl --user {verb} {u})",
                u = u.clone(),
                verb = verb
            ));
        }
        appel(&["stop", u.as_str()]);
        noted.push(format!("unit {u} {}", cut.word()));
        done.push(match cut {
            UnitCut::Disable => crate::tr!("{u} désactivé", u = u.clone()),
            UnitCut::Mask => crate::tr!("{u} masqué pour ce compte", u = u.clone()),
        });
    }
    record(&noted);
    // 3. Le processus en cours : arrêté seulement si l'agent de hyprdesk
    // tourne, inscrit ou en attente de la place (sinon, la session perdrait
    // tout agent).
    let still: Vec<(String, u32)> = {
        let procs: Vec<(String, u32)> = crate::procfs::mine()
            .iter()
            .map(|p| (p.comm(), p.pid))
            .collect();
        running_agents(&procs)
    };
    if !still.is_empty() {
        if ours_waiting() || ours_active() {
            for (a, pid) in &still {
                // SAFETY : kill n'a pas de précondition ; processus du compte (procfs::mine).
                if unsafe { libc::kill(*pid as i32, libc::SIGTERM) } == 0 {
                    done.push(crate::tr!(
                        "{a} arrêté (pid {pid})",
                        a = a.clone(),
                        pid = pid
                    ));
                }
            }
            // L'agent de hyprdesk réessaie toutes les 5 s.
            for _ in 0..30 {
                if ours_active() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        } else {
            done.push(crate::tr!(
                "{a} laissé en marche : l'agent de hyprdesk ne tourne pas ici ; il prendra la place à la prochaine connexion",
                a = still[0].0.clone()
            ));
        }
    }
    if ours_active() {
        done.push(crate::i18n::tr("l'agent polkit de hyprdesk tient la session").to_string());
    } else if !still.is_empty() && ours_waiting() {
        return Err(crate::tr!(
            "{d}\nl'agent de hyprdesk n'a pas pris la place : {s}",
            d = done.join("\n"),
            s = crate::polkit::state().text()
        ));
    } else if done.is_empty() {
        done.push(crate::i18n::tr("aucun autre agent polkit : rien à faire").to_string());
    }
    Ok(done.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_reconnus() {
        assert_eq!(
            agent_of("/usr/libexec/kf6/polkit-kde-authentication-agent-1"),
            Some("polkit-kde-authentication-agent-1")
        );
        assert_eq!(
            agent_of(
                "sh -c 'sleep 2 && /usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1'"
            ),
            Some("polkit-gnome-authentication-agent-1")
        );
        assert_eq!(
            agent_of("systemctl --user start hyprpolkitagent.service"),
            Some("hyprpolkitagent")
        );
        assert_eq!(agent_of("hyprpolkitagent.service"), Some("hyprpolkitagent"));
        // L'agent de hyprdesk et ce qui ressemble sans l'être.
        assert_eq!(agent_of("/home/u/.local/bin/hyprdesk-polkit"), None);
        assert_eq!(agent_of("polkit-agent-helper-1"), None);
        assert_eq!(agent_of("waybar"), None);
    }

    /// Le cas du portable : la ligne de hyprland.lua déjà coupée, celle de
    /// `ui/startup.lua`, chargé par `ui/init.lua`, restée active.
    #[test]
    fn lignes_des_fichiers_charges() {
        let d = std::env::temp_dir().join(format!("hyprdesk-polkit-take-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("ui")).unwrap();
        std::fs::write(
            d.join("hyprland.lua"),
            "require(\"monitors\")\nhl.on(\"hyprland.start\", function()\n    -- hl.exec_cmd(\"/usr/lib/polkit-kde-authentication-agent-1\") -- hyprdesk : ménage\nend)\nrequire(\"ui/init\")\n",
        )
        .unwrap();
        std::fs::write(d.join("ui/init.lua"), "require(\"ui/startup\")\n").unwrap();
        let startup = "hl.on(\"hyprland.start\", function()\n    hl.exec_cmd(\"dbus-update-activation-environment --systemd WAYLAND_DISPLAY\")\n    hl.exec_cmd(\"/usr/lib/polkit-kde-authentication-agent-1\")\n    hl.exec_cmd(\"wl-paste --watch cliphist store\")\nend)\n";
        std::fs::write(d.join("ui/startup.lua"), startup).unwrap();
        assert_eq!(
            loaded_files(&d),
            ["hyprland.lua", "ui/init.lua", "ui/startup.lua"]
        );
        let found: Vec<StartLine> = loaded_files(&d)
            .iter()
            .flat_map(|f| start_lines(f, &std::fs::read_to_string(d.join(f)).unwrap()))
            .collect();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].file, "ui/startup.lua");
        assert_eq!(found[0].line, 2);
        assert_eq!(found[0].agent, "polkit-kde-authentication-agent-1");
        // Mise en commentaire : la note que la désinstallation reconnaît.
        let fix = crate::hyprcheck::Fix::CommentIn {
            file: found[0].file.clone(),
            line: found[0].line,
            text: found[0].text.clone(),
            note: NOTE.into(),
        };
        let (out, n) = crate::hyprcheck::commented(startup, "ui/startup.lua", &[fix]);
        assert_eq!(n, 1);
        assert!(out.contains(
            "    -- hl.exec_cmd(\"/usr/lib/polkit-kde-authentication-agent-1\") -- géré par hyprdesk (agent polkit)\n"
        ));
        assert!(start_lines("ui/startup.lua", &out).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn services_actives() {
        let show = "Id=hyprpolkitagent.service\nExecStart={ path=/usr/lib/hyprpolkitagent/hyprpolkitagent ; argv[]=/usr/lib/hyprpolkitagent/hyprpolkitagent ; ignore_errors=no }\nUnitFileState=enabled\n\n\
Id=pipewire.service\nExecStart={ path=/usr/bin/pipewire ; argv[]=/usr/bin/pipewire }\nUnitFileState=enabled\n\n\
Id=polkit-gnome.service\nExecStart={ path=/usr/libexec/polkit-gnome-authentication-agent-1 ; argv[]=… }\nUnitFileState=enabled\n\n\
Id=plasma-polkit-agent.service\nExecStart={ path=/usr/lib/polkit-kde-authentication-agent-1 ; argv[]=… }\nUnitFileState=static\n";
        let u = agent_units(show, |id| id == "hyprpolkitagent.service");
        assert_eq!(
            u,
            [
                ("hyprpolkitagent.service".to_string(), UnitCut::Disable),
                ("polkit-gnome.service".to_string(), UnitCut::Mask),
            ]
        );
    }

    #[test]
    fn processus_en_cours() {
        let procs = vec![
            ("polkit-kde-auth".to_string(), 12),
            ("hyprdesk-polkit".to_string(), 13),
            ("hyprpolkitagent".to_string(), 14),
            ("kitty".to_string(), 15),
        ];
        assert_eq!(
            running_agents(&procs),
            [
                ("polkit-kde-authentication-agent-1".to_string(), 12),
                ("hyprpolkitagent".to_string(), 14),
            ]
        );
    }
}
