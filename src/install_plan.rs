//! Mode d'installation et plan de l'installation (MLG-423).
//!
//! Deux modes, choisis à l'installation et retenus par la clé `install_mode` :
//!
//! - [`Mode::Full`] (installation complète) : écran de connexion hyprdesk (greetd),
//!   session « hyprdesk » dans `wayland-sessions` ;
//! - [`Mode::Hyprland`] (dans la session courante) : la session Hyprland de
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

use crate::compositeur::Compositeur;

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
            Mode::Full => crate::tr!("installation complète").to_string(),
            Mode::Hyprland => crate::tr!("dans la session courante").to_string(),
        }
    }

    fn detail_on(self, c: Compositeur) -> String {
        match (self, c) {
            (Mode::Hyprland, Compositeur::Kinesis) => crate::tr!(
                "votre gestionnaire de connexion et votre session restent ; la session « kinesis_desktop » ouvre le bureau"
            )
            .to_string(),
            _ => self.detail(),
        }
    }

    /// Ce que le mode installe ou garde.
    pub fn detail(self) -> String {
        match self {
            Mode::Full => crate::tr!(
                "écran de connexion Kinesis (greetd), session « hyprdesk », Kinesis par défaut pour les services du bureau"
            )
            .to_string(),
            Mode::Hyprland => crate::tr!(
                "votre session Hyprland et votre gestionnaire de connexion restent ; Kinesis démarre depuis hyprland.lua"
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

/// Résultat d'un contrôle du poste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Ok,
    /// Manque, et l'installation le pose.
    Todo,
    /// L'installation s'arrêterait dessus, avant toute modification.
    Bad,
}

/// Contrôle du poste, relevé avant toute question.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub id: String,
    pub state: CheckState,
    pub label: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub choices: Vec<Choice>,
    pub steps: Vec<Step>,
    /// Vide quand install.sh est d'avant ces lignes.
    pub checks: Vec<Check>,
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
            "check" => {
                if f.len() < 5 {
                    return Err(bad());
                }
                plan.checks.push(Check {
                    id: f[1].to_string(),
                    state: match f[2] {
                        "ok" => CheckState::Ok,
                        "todo" => CheckState::Todo,
                        "bad" => CheckState::Bad,
                        _ => return Err(bad()),
                    },
                    label: f[3].to_string(),
                    detail: f[4].to_string(),
                });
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

// -- Gestes root ---------------------------------------------------------------------
// Sous l'assistant iced, les gestes root d'install.sh (`hyprdesk_root`,
// scripts/deps.sh) passent par pkexec quand un agent polkit tient la session :
// l'autorisation se demande dans une fenêtre, pas au terminal. Sans agent (ou
// sans pkexec), sudo au terminal d'où l'installation est partie, raison dite.

/// Comment install.sh obtient les droits root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Root {
    /// pkexec, avec l'agent polkit nommé.
    Pkexec(String),
    /// sudo au terminal ; la raison (pas d'agent, pas de pkexec).
    Sudo(String),
}

impl Root {
    /// Valeur de `HYPRDESK_ROOT_VIA` pour install.sh.
    pub fn via(&self) -> &'static str {
        match self {
            Root::Pkexec(_) => "pkexec",
            Root::Sudo(_) => "sudo",
        }
    }
}

/// Le moyen d'après l'agent polkit en place et la présence de pkexec.
pub fn root_method(agent: Option<String>, has_pkexec: bool) -> Root {
    match agent {
        Some(a) if has_pkexec => Root::Pkexec(a),
        Some(_) => Root::Sudo(crate::tr!("pkexec absent").to_string()),
        None => Root::Sudo(crate::tr!("aucun agent polkit dans la session").to_string()),
    }
}

/// Agent polkit de la session : celui de hyprdesk (`hyprdesk-polkit`), ou
/// un autre (hyprpolkitagent, polkit-gnome…).
pub fn polkit_agent() -> Option<String> {
    let ours = crate::companion::POLKIT;
    crate::procfs::mine()
        .iter()
        .any(|p| p.comm() == ours[..ours.len().min(15)])
        .then(|| ours.to_string())
        .or_else(crate::takeover::polkit_holder)
}

// -- État de l'installation (doctor, Réglages) ----------------------------------------

/// Ce qui est en place, d'après la configuration et le système.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Installed {
    /// Mode retenu (`install_mode`) ; `None` : installation d'avant MLG-423,
    /// ou paquet posé sans install.sh.
    pub mode: Option<Mode>,
    /// L'écran de connexion de hyprdesk tient la connexion (greetd).
    pub greeter_ours: bool,
    /// Gestionnaire de connexion en place (unité systemd), s'il y en a un.
    pub dm: Option<String>,
    /// Session « hyprdesk » dans wayland-sessions.
    pub session: bool,
    /// Sa commande (`Exec`, codes de champ retirés), si elle est lisible.
    pub session_exec: Option<String>,
    /// Le fichier de cette session.
    pub session_fichier: String,
    /// Le veilleur `start-hyprland` (Hyprland 0.53 et plus) est là.
    pub wrapper: bool,
    /// Le compositeur de la session, sinon celui qui est installé.
    pub compositeur: Compositeur,
    /// Le Hyprland de cette session ; `None` hors de Hyprland.
    pub launch: Option<Launch>,
}

/// Comment le Hyprland de cette session a été lancé (MLG-459).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Launch {
    /// Sous le veilleur `start-hyprland` (Hyprland reçoit `--watchdog-fd`).
    pub watchdog: bool,
    /// Session choisie à la connexion (`XDG_SESSION_DESKTOP`).
    pub session_id: Option<String>,
    /// Sa commande, si son fichier est trouvé dans wayland-sessions.
    pub session_exec: Option<String>,
}

/// Vrai si la commande d'une session lance Hyprland lui-même, sans le
/// veilleur `start-hyprland` (`Hyprland`, `/usr/bin/hyprland`, précédé ou non
/// de `env VAR=…`) : Hyprland 0.57 avertit alors au démarrage.
pub fn bare_hyprland(exec: &str) -> bool {
    exec.split_whitespace()
        .find(|w| *w != "env" && !(w.contains('=') && !w.starts_with('-')))
        .and_then(|w| w.rsplit('/').next())
        .is_some_and(|prog| prog.eq_ignore_ascii_case("hyprland"))
}

/// Vrai si la ligne de commande d'un Hyprland (`/proc/<pid>/cmdline`,
/// arguments terminés par des zéros) porte la marque du veilleur.
pub fn under_watchdog(cmdline: &[u8]) -> bool {
    cmdline
        .split(|b| *b == 0)
        .any(|a| a == b"--watchdog-fd" || a.starts_with(b"--watchdog-fd="))
}

/// PID inscrit dans `hyprland.lock` (sa première ligne).
fn lock_pid(lock: &str) -> Option<u32> {
    lock.lines().next()?.trim().parse().ok()
}

/// Le Hyprland de cette session, d'après `$XDG_RUNTIME_DIR/hypr/<signature>/hyprland.lock`.
fn hyprland_launch() -> Option<Launch> {
    if !crate::compositeur::actuel().veilleur() {
        return None;
    }
    let lock =
        std::fs::read_to_string(crate::compositeur::session::dossier()?.join("hyprland.lock"))
            .ok()?;
    let cmdline = std::fs::read(format!("/proc/{}/cmdline", lock_pid(&lock)?)).ok()?;
    let session_id = std::env::var("XDG_SESSION_DESKTOP")
        .ok()
        .filter(|s| !s.is_empty());
    let session_exec = session_id.as_ref().and_then(|id| {
        crate::greeter::sessions()
            .into_iter()
            .find(|s| s.wayland && s.id.eq_ignore_ascii_case(id))
            .map(|s| s.exec)
    });
    Some(Launch {
        watchdog: under_watchdog(&cmdline),
        session_id,
        session_exec,
    })
}

/// Commande (`Exec`) d'un fichier de session.
fn session_exec_of(path: &str) -> Option<String> {
    let src = std::fs::read_to_string(path).ok()?;
    let e = crate::launch::parse_desktop_entry(&src, "")?;
    Some(crate::launch::strip_field_codes(&e.exec))
}

/// Vrai si `start-hyprland` est dans le PATH (ou /usr/bin).
fn has_wrapper() -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .chain(["/usr/bin".into()])
        .any(|d| d.join("start-hyprland").is_file())
}

/// Fichier de la session « hyprdesk » (bureau complet).
pub const SESSION_FILE: &str = "/usr/share/wayland-sessions/hyprdesk.desktop";

/// Celle de Kinesis : du paquet kinesis_desktop, sinon de l'installateur de
/// Kinesis (`session/install.sh`).
pub const SESSION_KINESIS: &str = "/usr/share/wayland-sessions/kinesis_desktop.desktop";
const SESSION_KINESIS_SOURCES: &str = "/usr/share/wayland-sessions/kinesis-hyprdesk.desktop";

fn session_kinesis() -> &'static str {
    let la = |f: &str| std::path::Path::new(f).exists();
    if !la(SESSION_KINESIS) && la(SESSION_KINESIS_SOURCES) {
        SESSION_KINESIS_SOURCES
    } else {
        SESSION_KINESIS
    }
}

/// Relevé pour `hyprdesk doctor` et Réglages → À propos.
pub fn installed(install_mode: &str) -> Installed {
    let st = crate::greeter_setup::status();
    let compositeur = crate::compositeur::actuel();
    let session = match compositeur {
        Compositeur::Hyprland => SESSION_FILE,
        Compositeur::Kinesis => session_kinesis(),
    };
    Installed {
        mode: retained(install_mode),
        greeter_ours: st.ours && st.on_greetd(),
        dm: st.dm.clone(),
        session: std::path::Path::new(session).exists(),
        session_exec: session_exec_of(session),
        session_fichier: session.into(),
        wrapper: has_wrapper(),
        compositeur,
        launch: hyprland_launch(),
    }
}

/// Une ligne : le mode et ce qu'il tient (Réglages → À propos).
pub fn summary(i: &Installed) -> String {
    let screen = if i.greeter_ours {
        crate::tr!("écran de connexion de hyprdesk").to_string()
    } else {
        match &i.dm {
            Some(dm) => crate::tr!(
                "écran de connexion : {dm}",
                dm = crate::greeter_setup::dm_label(dm)
            ),
            None => crate::tr!("sans gestionnaire de connexion").to_string(),
        }
    };
    match i.mode {
        Some(m) => format!("{} · {screen}", m.label()),
        None => crate::tr!("mode non retenu · {s}", s = screen),
    }
}

/// Section « Installation » de `hyprdesk doctor` : le mode, ce qui doit
/// l'accompagner, ce qui ne va pas et comment y remédier.
pub fn report(i: &Installed) -> String {
    let mut lines: Vec<(bool, String)> = Vec::new();
    match i.mode {
        Some(m) => lines.push((
            true,
            crate::tr!(
                "mode : {m} ({d})",
                m = m.label(),
                d = m.detail_on(i.compositeur)
            ),
        )),
        None => lines.push((
            false,
            crate::tr!(
                "mode non retenu (installation d'avant ce choix, ou paquet seul) : ./scripts/install.sh --mode full|hyprland le fixe, ou hyprdesk config set install_mode full|hyprland"
            )
            .to_string(),
        )),
    }
    let dm =
        i.dm.as_deref()
            .map(crate::greeter_setup::dm_label)
            .unwrap_or_else(|| crate::tr!("aucun").to_string());
    match i.mode {
        Some(Mode::Full) => {
            lines.push(if i.greeter_ours {
                (
                    true,
                    crate::tr!("écran de connexion : celui de hyprdesk (greetd)").to_string(),
                )
            } else {
                (
                    false,
                    crate::tr!(
                        "écran de connexion : {dm}, pas celui de hyprdesk ; ./scripts/install.sh --mode full le pose",
                        dm = dm.clone()
                    ),
                )
            });
            let bare = i.session_exec.as_deref().is_some_and(bare_hyprland);
            lines.push(if i.compositeur == Compositeur::Kinesis {
                if i.session {
                    (
                        true,
                        crate::tr!(
                            "session « kinesis_desktop » : {f}",
                            f = i.session_fichier
                        ),
                    )
                } else {
                    (
                        false,
                        crate::tr!(
                            "session « kinesis_desktop » absente ({f}) : le paquet kinesis_desktop la pose",
                            f = i.session_fichier
                        ),
                    )
                }
            } else if i.session && bare {
                (
                    false,
                    crate::tr!(
                        "session « hyprdesk » : {f} lance Hyprland sans start-hyprland ; ./scripts/update.sh (ou ./scripts/install.sh) la remet à jour, effet à la prochaine connexion",
                        f = SESSION_FILE
                    ),
                )
            } else if i.session {
                (
                    true,
                    crate::tr!("session « hyprdesk » : {f}", f = SESSION_FILE),
                )
            } else {
                (
                    false,
                    crate::tr!(
                        "session « hyprdesk » absente ({f}) : ./scripts/install.sh --mode full la pose",
                        f = SESSION_FILE
                    ),
                )
            });
            if i.compositeur == Compositeur::Hyprland && i.session && !bare && !i.wrapper {
                lines.push((
                    false,
                    crate::tr!(
                        "start-hyprland introuvable : la session « hyprdesk » le lance ; Hyprland 0.53 ou plus le fournit"
                    )
                    .to_string(),
                ));
            }
        }
        Some(Mode::Hyprland) => lines.push(if i.greeter_ours {
            (
                false,
                crate::tr!(
                    "écran de connexion de hyprdesk encore en place : ./scripts/install.sh --mode hyprland rend le gestionnaire d'avant"
                )
                .to_string(),
            )
        } else {
            (
                true,
                crate::tr!("écran de connexion : {dm}, gardé", dm = dm.clone()),
            )
        }),
        None => lines.push((
            true,
            if i.greeter_ours {
                crate::tr!("écran de connexion : celui de hyprdesk (greetd)").to_string()
            } else {
                crate::tr!("écran de connexion : {dm}", dm = dm.clone())
            },
        )),
    }
    if let Some(l) = &i.launch {
        lines.push(launch_line(l));
    }
    let mut s = crate::i18n::tr("Installation :").to_string();
    for (ok, l) in lines {
        s += &format!("\n  {} {l}", if ok { "✓" } else { "✗" });
    }
    s += &format!(
        "\n  · {}",
        crate::tr!(
            "changer de mode : ./scripts/install.sh --mode full|hyprland (sous Wayland, l'assistant iced ; --no-gui : au terminal)"
        )
    );
    s
}

/// Ligne « lancement » de doctor (MLG-459) : Hyprland par son veilleur, ou
/// la session qui le lance directement et le conseil. Rien n'est changé :
/// dans Hyprland, le gestionnaire de connexion reste celui de l'utilisateur.
fn launch_line(l: &Launch) -> (bool, String) {
    if l.watchdog {
        return (
            true,
            crate::tr!("Hyprland lancé par start-hyprland (veilleur)").to_string(),
        );
    }
    let id = l.session_id.clone().unwrap_or_else(|| "?".into());
    let s = match &l.session_exec {
        Some(e) => format!("« {id} » (Exec={e})"),
        None => format!("« {id} »"),
    };
    let ours = id.eq_ignore_ascii_case("hyprdesk");
    let bare = l.session_exec.as_deref().map(bare_hyprland);
    let msg = match (ours, bare) {
        (true, Some(false)) => crate::tr!(
            "Hyprland lancé sans start-hyprland (avertissement au démarrage) : la session {s} est à jour, effet à la prochaine connexion",
            s = s
        ),
        (true, _) => crate::tr!(
            "Hyprland lancé sans start-hyprland (avertissement au démarrage) : la session {s} lance Hyprland directement ; ./scripts/update.sh la remet à jour, effet à la prochaine connexion",
            s = s
        ),
        (false, Some(false)) => crate::tr!(
            "Hyprland lancé sans start-hyprland (avertissement au démarrage) : la session {s} passe pourtant par lui ; effet à la prochaine connexion, ou, lancé à la main, préférer start-hyprland",
            s = s
        ),
        (false, _) => crate::tr!(
            "Hyprland lancé sans start-hyprland (avertissement au démarrage) : la session {s} lance Hyprland directement. Conseil : choisir à la connexion une session qui passe par start-hyprland (celle de Hyprland : Exec=start-hyprland), ou le mettre dans la sienne ; hyprdesk ne touche pas au gestionnaire de connexion",
            s = s
        ),
    };
    (false, msg)
}

// -- Évènements de l'installation ---------------------------------------------------
// `install.sh` conduit par l'assistant iced écrit une ligne par évènement dans
// le fichier `HYPRDESK_INSTALL_EVENTS` (`hd_event` de scripts/ui.sh), champs
// séparés par une tabulation : `log <journal>`, `step <id> <n> <total>
// <titre>`, `warn <texte>`, `fail <n> <titre> <ligne>`, `end <verdict>`,
// `plan <id> <icône> <titre>` (étape annoncée). `update.sh` conduit par la
// fenêtre de mise à jour (MLG-554) écrit les mêmes ; ceux d'`install.sh`
// qu'il lance sont préfixés de `sub` (avancement de l'étape en cours).

/// Issue de l'installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Installée et en marche.
    Ok,
    /// Installée, il reste des choses à faire (bilan).
    Todo,
    /// Arrêtée sur une erreur.
    Failed,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Journal complet de l'installation.
    Log(String),
    Step {
        id: String,
        n: usize,
        total: usize,
        title: String,
    },
    Warn(String),
    Fail {
        n: usize,
        title: String,
        line: String,
    },
    End(Verdict),
    /// Étape annoncée, à venir (ajoutée si son id manque).
    Plan(Step),
    /// Évènement d'un script lancé par l'étape en cours (install.sh dans
    /// update.sh).
    Sub(Box<Event>),
}

/// Une ligne d'évènement ; `None` pour une ligne vide, d'un genre inconnu
/// ou mal formée (rien ne doit arrêter le suivi).
pub fn parse_event(line: &str) -> Option<Event> {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(rest) = line.strip_prefix("sub\t") {
        return parse_event(rest)
            .filter(|e| !matches!(e, Event::Sub(_)))
            .map(|e| Event::Sub(Box::new(e)));
    }
    let f: Vec<&str> = line.split('\t').collect();
    let num = |i: usize| f.get(i).and_then(|v| v.trim().parse::<usize>().ok());
    let field = |i: usize| f.get(i).map(|s| s.to_string()).unwrap_or_default();
    match f[0] {
        "log" if f.len() >= 2 && !f[1].is_empty() => Some(Event::Log(field(1))),
        "step" if f.len() >= 5 => Some(Event::Step {
            id: field(1),
            n: num(2)?,
            total: num(3).unwrap_or(0),
            title: field(4),
        }),
        "warn" if f.len() >= 2 => Some(Event::Warn(field(1))),
        "fail" => Some(Event::Fail {
            n: num(1).unwrap_or(0),
            title: field(2),
            line: field(3),
        }),
        "end" => Some(Event::End(match f.get(1).map(|s| s.trim()) {
            Some("ok") => Verdict::Ok,
            Some("todo") => Verdict::Todo,
            _ => Verdict::Failed,
        })),
        "plan" if f.len() >= 4 && !f[1].is_empty() => Some(Event::Plan(Step {
            id: field(1),
            icon: field(2),
            label: field(3),
        })),
        _ => None,
    }
}

/// Lecture au fil de l'eau : les octets reçus, découpés en lignes entières
/// (la dernière, incomplète, attend la suite).
#[derive(Debug, Default)]
pub struct EventReader {
    pending: Vec<u8>,
}

impl EventReader {
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event> {
        self.pending.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(i) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=i).collect();
            if let Some(e) = parse_event(&String::from_utf8_lossy(&line)) {
                out.push(e);
            }
        }
        out
    }
}

/// État d'une étape dans l'avancement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Pending,
    Running,
    Done,
    Failed,
}

/// Avancement d'un script lancé par l'étape en cours (install.sh dans
/// update.sh) : son étape, son rang, son total.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubProgress {
    pub n: usize,
    pub total: usize,
    pub title: String,
    pub verdict: Option<Verdict>,
}

impl SubProgress {
    /// Part faite, de 0 à 1 ; `None` sans total connu.
    pub fn fraction(&self) -> Option<f32> {
        if self.verdict.is_some() {
            return Some(1.0);
        }
        (self.total > 0)
            .then(|| ((self.n.saturating_sub(1) as f32 + 0.5) / self.total as f32).clamp(0.0, 1.0))
    }
}

/// Avancement de l'installation, d'après ses évènements.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub steps: Vec<(Step, StepState)>,
    pub warnings: Vec<String>,
    pub log: Option<String>,
    pub verdict: Option<Verdict>,
    /// Échec : ligne d'install.sh.
    pub failed_at: Option<String>,
    /// Avancement de l'étape en cours, quand elle lance un script à étapes ;
    /// remis à zéro à l'étape suivante.
    pub sub: Option<SubProgress>,
}

impl Progress {
    /// Les étapes attendues (plan des réponses), toutes à venir.
    pub fn new(steps: &[Step]) -> Self {
        Progress {
            steps: steps
                .iter()
                .map(|s| (s.clone(), StepState::Pending))
                .collect(),
            warnings: Vec::new(),
            log: None,
            verdict: None,
            failed_at: None,
            sub: None,
        }
    }

    /// L'étape en cours : celle qui tourne, sinon celle qui a échoué (une
    /// mise à jour continue après l'échec d'une étape).
    pub fn current(&self) -> Option<usize> {
        self.steps
            .iter()
            .position(|(_, st)| *st == StepState::Running)
            .or_else(|| {
                self.steps
                    .iter()
                    .position(|(_, st)| *st == StepState::Failed)
            })
    }

    pub fn apply(&mut self, e: &Event) {
        match e {
            Event::Log(p) => self.log = Some(p.clone()),
            Event::Step { id, n, title, .. } => {
                // Par son id ; sinon par son rang ; sinon ajoutée (étape que
                // le plan n'avait pas prévue).
                let i = self
                    .steps
                    .iter()
                    .position(|(s, _)| !id.is_empty() && s.id == *id)
                    .or_else(|| (id.is_empty() && *n >= 1 && *n <= self.steps.len()).then(|| n - 1))
                    .unwrap_or_else(|| {
                        let at = (*n).saturating_sub(1).min(self.steps.len());
                        self.steps.insert(
                            at,
                            (
                                Step {
                                    id: id.clone(),
                                    icon: "•".into(),
                                    label: title.clone(),
                                },
                                StepState::Pending,
                            ),
                        );
                        at
                    });
                for (k, (_, st)) in self.steps.iter_mut().enumerate() {
                    if k < i && *st != StepState::Failed {
                        *st = StepState::Done;
                    }
                }
                if !title.is_empty() {
                    self.steps[i].0.label = title.clone();
                }
                self.steps[i].1 = StepState::Running;
                self.sub = None;
            }
            Event::Plan(step) => {
                if !self.steps.iter().any(|(s, _)| s.id == step.id) {
                    self.steps.push((step.clone(), StepState::Pending));
                }
            }
            Event::Sub(e) => self.apply_sub(e),
            Event::Warn(w) => {
                if !w.trim().is_empty() {
                    self.warnings.push(w.clone());
                }
            }
            Event::Fail { line, .. } => {
                match self.current() {
                    Some(i) => self.steps[i].1 = StepState::Failed,
                    None => {
                        if let Some((_, st)) = self.steps.first_mut() {
                            *st = StepState::Failed;
                        }
                    }
                }
                self.failed_at = Some(line.clone()).filter(|l| !l.is_empty());
                self.verdict = Some(Verdict::Failed);
            }
            Event::End(v) => {
                if *v != Verdict::Failed {
                    for (_, st) in self.steps.iter_mut() {
                        if *st == StepState::Running {
                            *st = StepState::Done;
                        }
                    }
                } else if let Some(i) = self.current() {
                    self.steps[i].1 = StepState::Failed;
                }
                // Un échec déjà lu prime sur la fin.
                if self.verdict != Some(Verdict::Failed) {
                    self.verdict = Some(*v);
                }
            }
        }
    }

    /// Évènement du script lancé par l'étape en cours : son avancement, ses
    /// avertissements ; son échec marque l'étape, pas la fin du tout (le
    /// script parent continue et dit son verdict).
    fn apply_sub(&mut self, e: &Event) {
        let sub = self.sub.get_or_insert_with(SubProgress::default);
        match e {
            Event::Step {
                n, total, title, ..
            } => {
                sub.n = *n;
                sub.total = *total;
                sub.title = title.clone();
            }
            Event::Fail { .. } | Event::End(Verdict::Failed) => {
                sub.verdict = Some(Verdict::Failed);
                if let Some(i) = self.current() {
                    self.steps[i].1 = StepState::Failed;
                }
            }
            Event::End(v) => {
                if sub.verdict != Some(Verdict::Failed) {
                    sub.verdict = Some(*v);
                }
            }
            Event::Warn(w) => {
                if !w.trim().is_empty() {
                    self.warnings.push(w.clone());
                }
            }
            Event::Log(p) => {
                if self.log.is_none() {
                    self.log = Some(p.clone());
                }
            }
            Event::Plan(_) | Event::Sub(_) => {}
        }
    }

    /// Part faite, de 0 à 1 (1 à la fin réussie).
    pub fn fraction(&self) -> f32 {
        if matches!(self.verdict, Some(Verdict::Ok | Verdict::Todo)) {
            return 1.0;
        }
        if self.steps.is_empty() {
            return 0.0;
        }
        let done = self
            .steps
            .iter()
            .filter(|(_, st)| *st == StepState::Done)
            .count() as f32;
        let running = self.steps.iter().any(|(_, st)| *st == StepState::Running) as u8 as f32;
        let part = self
            .sub
            .as_ref()
            .and_then(SubProgress::fraction)
            .unwrap_or(0.5);
        ((done + part * running) / self.steps.len() as f32).clamp(0.0, 1.0)
    }
}

/// Évènements d'une installation simulée (`--dry-run`) : chaque étape du
/// plan, puis une fin réussie ; rien n'est lancé.
pub fn simulate(steps: &[Step]) -> Vec<Event> {
    let total = steps.len();
    let mut out: Vec<Event> = steps
        .iter()
        .enumerate()
        .map(|(i, s)| Event::Step {
            id: s.id.clone(),
            n: i + 1,
            total,
            title: s.label.clone(),
        })
        .collect();
    out.push(Event::End(Verdict::Ok));
    out
}

/// Les `n` dernières lignes lisibles d'un journal : séquences de couleur
/// retirées, retours chariot (spinners) ramenés à leur dernier état.
pub fn log_tail(text: &str, n: usize) -> Vec<String> {
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| {
            let l = l.rsplit('\r').find(|s| !s.trim().is_empty()).unwrap_or("");
            strip_ansi(l).trim_end().to_string()
        })
        .filter(|l| !l.trim().is_empty())
        .collect();
    let skip = lines.len().saturating_sub(n);
    lines.drain(..skip);
    lines
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                // Paramètres puis une lettre finale.
                for c in it.by_ref() {
                    if c.is_ascii_alphabetic() || c == '~' {
                        break;
                    }
                }
            } else {
                it.next();
            }
        } else if c != '\u{7}' {
            out.push(c);
        }
    }
    out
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
    fn lit_les_controles_du_poste() {
        // Un install.sh d'avant n'en donne pas.
        assert!(parse(&sample()).unwrap().checks.is_empty());
        let p = parse(
            "plan\t1\ncheck\tarch\tok\tArchitecture\tx86_64\ncheck\tprereq\ttodo\twayland\t\ncheck\tdisk\tbad\tEspace libre\t1 Gio",
        )
        .unwrap();
        assert_eq!(
            p.checks.iter().map(|c| c.state).collect::<Vec<_>>(),
            [CheckState::Ok, CheckState::Todo, CheckState::Bad]
        );
        assert_eq!(p.checks[0].detail, "x86_64");
        assert_eq!(p.checks[1].label, "wayland");
        assert!(parse("plan\t1\ncheck\tarch\tpeut-être\tArchitecture\t").is_err());
        assert!(parse("plan\t1\ncheck\tarch\tok").is_err());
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

    /// Mise à jour (MLG-554) : étapes annoncées par update.sh, celles
    /// d'install.sh lancé dedans comme avancement de l'étape en cours ; son
    /// échec marque l'étape sans finir le tout.
    #[test]
    fn mise_a_jour_etapes_annoncees_et_sous_etapes() {
        let mut p = Progress::new(&[]);
        let ev = |l: &str| parse_event(l).unwrap();
        p.apply(&ev("plan\tupdate-check\t🔎\tCe qui a changé"));
        p.apply(&ev("step\tupdate-check\t1\t0\tCe qui a changé"));
        p.apply(&ev("plan\tupdate-hyprdesk\t📦\thyprdesk"));
        p.apply(&ev("plan\tupdate-lyra\t🤖\tLYRA"));
        // Annoncée deux fois : une seule ligne.
        p.apply(&ev("plan\tupdate-lyra\t🤖\tLYRA"));
        assert_eq!(p.steps.len(), 3);
        assert_eq!(p.steps[1].0.icon, "📦");
        p.apply(&ev("step\tupdate-hyprdesk\t2\t0\thyprdesk"));
        assert_eq!(p.current(), Some(1));
        assert_eq!(p.steps[0].1, StepState::Done);
        assert!((p.fraction() - 0.5).abs() < 1e-6);
        // Étapes d'install.sh : ni ajoutées, ni prises pour celles du tout.
        p.apply(&ev("sub\tstep\t\t1\t8\tContrôles préalables"));
        p.apply(&ev("sub\tstep\t\t6\t8\tDépendances facultatives"));
        assert_eq!(p.steps.len(), 3);
        let sub = p.sub.clone().unwrap();
        assert_eq!((sub.n, sub.total), (6, 8));
        assert!(p.fraction() > 0.5);
        p.apply(&ev("sub\twarn\tpas de lecteur"));
        assert_eq!(p.warnings, ["pas de lecteur"]);
        // install.sh échoue : l'étape aussi, pas la mise à jour.
        p.apply(&ev("sub\tfail\t6\tDépendances\t412"));
        p.apply(&ev("sub\tend\tfailed"));
        assert_eq!(p.steps[1].1, StepState::Failed);
        assert_eq!(p.verdict, None);
        p.apply(&ev("step\tupdate-lyra\t3\t0\tLYRA"));
        assert_eq!(p.current(), Some(2));
        assert_eq!(p.sub, None);
        assert_eq!(p.steps[1].1, StepState::Failed);
        p.apply(&ev("end\ttodo"));
        assert_eq!(p.verdict, Some(Verdict::Todo));
        assert_eq!(p.steps[2].1, StepState::Done);
        // Préfixe « sub » doublé : ignoré.
        assert_eq!(parse_event("sub\tsub\tend\tok"), None);
    }

    fn steps(ids: &[&str]) -> Vec<Step> {
        ids.iter()
            .map(|id| Step {
                id: id.to_string(),
                icon: "•".into(),
                label: id.to_uppercase(),
            })
            .collect()
    }

    #[test]
    fn lit_les_evenements() {
        assert_eq!(
            parse_event("step\tdeps\t2\t17\tPrérequis\n"),
            Some(Event::Step {
                id: "deps".into(),
                n: 2,
                total: 17,
                title: "Prérequis".into()
            })
        );
        assert_eq!(
            parse_event("log\t/tmp/install.log"),
            Some(Event::Log("/tmp/install.log".into()))
        );
        assert_eq!(
            parse_event("warn\tpas de lecteur"),
            Some(Event::Warn("pas de lecteur".into()))
        );
        assert_eq!(
            parse_event("fail\t3\tCompilation\t303"),
            Some(Event::Fail {
                n: 3,
                title: "Compilation".into(),
                line: "303".into()
            })
        );
        assert_eq!(parse_event("end\tok"), Some(Event::End(Verdict::Ok)));
        assert_eq!(parse_event("end\ttodo"), Some(Event::End(Verdict::Todo)));
        assert_eq!(parse_event("end\t?"), Some(Event::End(Verdict::Failed)));
        // Mal formées ou inconnues : sautées.
        assert_eq!(parse_event("step\tdeps\tdeux\t17\tPrérequis"), None);
        assert_eq!(parse_event("log\t"), None);
        assert_eq!(parse_event("futur\tx"), None);
        assert_eq!(parse_event(""), None);
    }

    #[test]
    fn lecture_au_fil_de_l_eau() {
        let mut r = EventReader::default();
        assert!(r.feed(b"step\tpreflight\t1\t2\tContr").is_empty());
        let e = r.feed("ôles\nwarn\tx\nend".as_bytes());
        assert_eq!(e.len(), 2);
        assert!(matches!(&e[0], Event::Step { title, .. } if title == "Contrôles"));
        // Un caractère coupé entre deux lectures reste entier.
        let bytes = "warn\tété\n".as_bytes();
        assert!(r.feed(b"\tok\n").len() == 1);
        assert!(r.feed(&bytes[..6]).is_empty(), "coupé au milieu de « é »");
        assert_eq!(r.feed(&bytes[6..]), vec![Event::Warn("été".into())]);
    }

    #[test]
    fn avancement() {
        let mut p = Progress::new(&steps(&["preflight", "deps", "binary", "greeter"]));
        assert_eq!(p.fraction(), 0.0);
        assert_eq!(p.current(), None);
        p.apply(&Event::Log("/l".into()));
        p.apply(&parse_event("step\tpreflight\t1\t4\tContrôles").unwrap());
        assert_eq!(p.current(), Some(0));
        assert_eq!(p.steps[0].0.label, "Contrôles");
        // Une étape sautée (pas d'évènement) compte faite quand la suivante part.
        p.apply(&parse_event("step\tbinary\t3\t4\tBinaire").unwrap());
        assert_eq!(p.steps[1].1, StepState::Done);
        assert_eq!(p.steps[2].1, StepState::Running);
        assert!((p.fraction() - 2.5 / 4.0).abs() < 1e-6);
        // Étape inconnue du plan : insérée à son rang.
        p.apply(&parse_event("step\tsurprise\t4\t5\tImprévue").unwrap());
        assert_eq!(p.steps.len(), 5);
        assert_eq!(p.steps[3].0.id, "surprise");
        assert_eq!(p.steps[3].1, StepState::Running);
        p.apply(&Event::Warn("attention".into()));
        p.apply(&Event::End(Verdict::Todo));
        assert_eq!(p.verdict, Some(Verdict::Todo));
        assert_eq!(p.steps[3].1, StepState::Done);
        assert_eq!(p.fraction(), 1.0);
        assert_eq!(p.warnings, ["attention"]);
        assert_eq!(p.log.as_deref(), Some("/l"));
    }

    #[test]
    fn echec() {
        let mut p = Progress::new(&steps(&["preflight", "build"]));
        p.apply(&parse_event("step\tbuild\t2\t2\tCompilation").unwrap());
        p.apply(&parse_event("fail\t2\tCompilation\t303").unwrap());
        assert_eq!(p.steps[1].1, StepState::Failed);
        assert_eq!(p.current(), Some(1));
        assert_eq!(p.failed_at.as_deref(), Some("303"));
        // La fin écrite après l'échec ne le masque pas.
        p.apply(&Event::End(Verdict::Ok));
        assert_eq!(p.verdict, Some(Verdict::Failed));
        assert!(p.fraction() < 1.0);
        // Échec avant toute étape : la première.
        let mut q = Progress::new(&steps(&["preflight"]));
        q.apply(&Event::Fail {
            n: 0,
            title: String::new(),
            line: String::new(),
        });
        assert_eq!(q.steps[0].1, StepState::Failed);
        assert_eq!(q.failed_at, None);
    }

    #[test]
    fn simulation() {
        let s = steps(&["preflight", "binary"]);
        let mut p = Progress::new(&s);
        let ev = simulate(&s);
        assert_eq!(ev.len(), 3);
        for e in &ev {
            p.apply(e);
        }
        assert_eq!(p.verdict, Some(Verdict::Ok));
        assert!(p.steps.iter().all(|(_, st)| *st == StepState::Done));
    }

    #[test]
    fn queue_du_journal() {
        let log = "un\n\x1b[32m✔\x1b[0m deux\n\n⠋ attente\r⠙ attente\r\x1b[K✔ fini\nquatre\n";
        assert_eq!(log_tail(log, 3), ["✔ deux", "✔ fini", "quatre"]);
        assert_eq!(log_tail(log, 10).len(), 4);
        assert!(log_tail("", 5).is_empty());
    }

    #[test]
    fn gestes_root() {
        assert_eq!(
            root_method(Some("hyprdesk-polkit".into()), true),
            Root::Pkexec("hyprdesk-polkit".into())
        );
        assert_eq!(root_method(Some("x".into()), true).via(), "pkexec");
        assert!(
            matches!(root_method(Some("x".into()), false), Root::Sudo(r) if r.contains("pkexec"))
        );
        assert!(matches!(root_method(None, true), Root::Sudo(r) if r.contains("polkit")));
        assert_eq!(root_method(None, true).via(), "sudo");
    }

    #[test]
    fn rapport_d_installation() {
        let full = Installed {
            mode: Some(Mode::Full),
            greeter_ours: true,
            dm: Some("greetd.service".into()),
            session: true,
            session_exec: Some("start-hyprland".into()),
            session_fichier: SESSION_FILE.into(),
            wrapper: true,
            compositeur: Compositeur::Hyprland,
            launch: None,
        };
        let r = report(&full);
        assert!(r.starts_with("Installation :"));
        assert!(!r.contains('✗'), "{r}");
        assert!(summary(&full).contains("écran de connexion de hyprdesk"));
        // Bureau complet sans son écran ni sa session : deux remèdes.
        let r = report(&Installed {
            greeter_ours: false,
            dm: Some("gdm.service".into()),
            session: false,
            ..full.clone()
        });
        assert_eq!(r.matches('✗').count(), 2, "{r}");
        assert!(r.contains("GDM") && r.contains("--mode full"));
        // Dans Hyprland : l'écran de hyprdesk resté en place est signalé.
        let h = Installed {
            mode: Some(Mode::Hyprland),
            greeter_ours: true,
            dm: Some("greetd.service".into()),
            session: true,
            ..Default::default()
        };
        assert!(report(&h).contains("✗ écran de connexion de hyprdesk encore en place"));
        let h = Installed {
            greeter_ours: false,
            dm: Some("sddm.service".into()),
            ..h
        };
        assert!(!report(&h).contains('✗'));
        assert!(summary(&h).contains("SDDM"));
        // Kinesis (QUO-17) : ni start-hyprland ni session d'Hyprland attendus.
        let k = Installed {
            compositeur: Compositeur::Kinesis,
            session_exec: Some("/usr/lib/kinesis_desktop/session".into()),
            session_fichier: SESSION_KINESIS.into(),
            wrapper: false,
            ..full.clone()
        };
        let r = report(&k);
        assert!(!r.contains('✗') && !r.contains("start-hyprland"), "{r}");
        assert!(r.contains(SESSION_KINESIS), "{r}");
        let r = report(&Installed {
            session: false,
            ..k.clone()
        });
        assert!(r.contains("le paquet kinesis_desktop"), "{r}");
        let k = Installed {
            mode: Some(Mode::Hyprland),
            greeter_ours: false,
            ..k
        };
        assert!(report(&k).contains("mode : dans la session courante"));
        // Mode non retenu : dit comment le fixer.
        let n = Installed::default();
        assert!(report(&n).contains("✗ mode non retenu"));
        assert!(summary(&n).starts_with("mode non retenu"));
    }

    #[test]
    fn hyprland_nu_ou_par_son_veilleur() {
        // MLG-459 : Hyprland 0.57 avertit quand il est lancé sans start-hyprland.
        assert!(bare_hyprland("Hyprland"));
        assert!(bare_hyprland("/usr/bin/Hyprland --config /etc/x.lua"));
        assert!(bare_hyprland("hyprland"));
        assert!(bare_hyprland("env WLR_NO_HARDWARE_CURSORS=1 Hyprland"));
        assert!(!bare_hyprland("start-hyprland"));
        assert!(!bare_hyprland("/usr/bin/start-hyprland"));
        assert!(!bare_hyprland(
            "start-hyprland -- --config /etc/greetd/hyprdesk-hyprland.lua"
        ));
        assert!(!bare_hyprland("uwsm start -e -D Hyprland hyprland.desktop"));
        assert!(!bare_hyprland(""));
        assert!(under_watchdog(b"Hyprland\0--watchdog-fd\x004\0"));
        assert!(under_watchdog(b"/usr/bin/Hyprland\0--watchdog-fd=4\0"));
        assert!(!under_watchdog(b"Hyprland\0"));
        assert!(!under_watchdog(b"Hyprland\0--config\0/etc/x.lua\0"));
        assert_eq!(lock_pid("8480\nwayland-1\n"), Some(8480));
        assert_eq!(lock_pid(""), None);
    }

    #[test]
    fn rapport_du_lancement() {
        let full = Installed {
            compositeur: Compositeur::Hyprland,
            mode: Some(Mode::Full),
            greeter_ours: true,
            dm: Some("greetd.service".into()),
            session: true,
            session_exec: Some("start-hyprland".into()),
            session_fichier: SESSION_FILE.into(),
            wrapper: true,
            launch: Some(Launch {
                watchdog: true,
                session_id: Some("hyprdesk".into()),
                session_exec: Some("start-hyprland".into()),
            }),
        };
        let r = report(&full);
        assert!(!r.contains('✗'), "{r}");
        assert!(r.contains("✓ Hyprland lancé par start-hyprland"), "{r}");
        // Session d'avant (Exec=Hyprland) : la session et le lancement, avec
        // le remède (update.sh) et l'effet à la prochaine connexion.
        let avant = Installed {
            session_exec: Some("Hyprland".into()),
            launch: Some(Launch {
                watchdog: false,
                session_id: Some("hyprdesk".into()),
                session_exec: Some("Hyprland".into()),
            }),
            ..full.clone()
        };
        let r = report(&avant);
        assert_eq!(r.matches('✗').count(), 2, "{r}");
        assert!(r.contains("lance Hyprland sans start-hyprland ; ./scripts/update.sh"));
        assert!(r.contains("« hyprdesk » (Exec=Hyprland) lance Hyprland directement"));
        assert!(r.contains("prochaine connexion"));
        // Session remise à jour, Hyprland encore celui d'avant : la prochaine connexion.
        let apres = Installed {
            session_exec: Some("start-hyprland".into()),
            launch: Some(Launch {
                watchdog: false,
                session_id: Some("hyprdesk".into()),
                session_exec: Some("start-hyprland".into()),
            }),
            ..full.clone()
        };
        let r = report(&apres);
        assert_eq!(r.matches('✗').count(), 1, "{r}");
        assert!(
            r.contains("est à jour, effet à la prochaine connexion"),
            "{r}"
        );
        // Veilleur absent (Hyprland trop ancien) : dit.
        let r = report(&Installed {
            wrapper: false,
            ..full.clone()
        });
        assert!(r.contains("✗ start-hyprland introuvable"), "{r}");
        // Dans Hyprland : la session de l'utilisateur lance Hyprland
        // directement ; le conseil, sans rien toucher.
        let h = Installed {
            compositeur: Compositeur::Hyprland,
            mode: Some(Mode::Hyprland),
            greeter_ours: false,
            dm: Some("sddm.service".into()),
            session: false,
            session_exec: None,
            session_fichier: SESSION_FILE.into(),
            wrapper: true,
            launch: Some(Launch {
                watchdog: false,
                session_id: Some("hyprland-perso".into()),
                session_exec: Some("Hyprland".into()),
            }),
        };
        let r = report(&h);
        assert_eq!(r.matches('✗').count(), 1, "{r}");
        assert!(r.contains("« hyprland-perso » (Exec=Hyprland) lance Hyprland directement"));
        assert!(r.contains("Conseil") && r.contains("ne touche pas au gestionnaire de connexion"));
        // Session inconnue (lancé depuis une console) : le même conseil.
        let r = report(&Installed {
            launch: Some(Launch::default()),
            ..h.clone()
        });
        assert!(r.contains("« ? » lance Hyprland directement"), "{r}");
        // Hors de Hyprland : pas de ligne de lancement.
        let r = report(&Installed { launch: None, ..h });
        assert!(!r.contains("start-hyprland"), "{r}");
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
