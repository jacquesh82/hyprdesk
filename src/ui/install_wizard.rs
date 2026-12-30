//! Assistant d'installation iced (MLG-423) : `hyprdesk install-wizard`.
//!
//! Sous Wayland, `scripts/install.sh` lancé sans option lui passe la main
//! (repli au terminal hors Wayland, avec `--defaults` ou `--no-gui`, et quand
//! le binaire est d'avant cet assistant). Les questions et les étapes ne sont
//! pas écrites ici : elles viennent du modèle `scripts/install-plan.sh`, lu
//! par `install.sh --plan` ([`crate::install_plan`]), le même que celui de
//! l'assistant texte. Les réponses redeviennent des options de `install.sh`,
//! lancé avec `--no-gui` ; l'avancement suit ses évènements
//! (`HYPRDESK_INSTALL_EVENTS`) et la queue de son journal. Les gestes root
//! passent par pkexec quand un agent polkit tient la session
//! (`HYPRDESK_ROOT_VIA=pkexec`), sinon par sudo, la raison dite au
//! récapitulatif. install.sh tourne dans un pseudo-terminal montré à droite
//! de la fenêtre (moteur et widget de HyprTerm) : sudo y demande le mot de
//! passe, on l'y tape, et le bilan final s'y lit. Avant le lancement, ce
//! panneau montre la commande que les réponses donnent.
//!
//! `--dry-run` : les mêmes pages, puis une installation simulée (les étapes
//! des réponses, relues par `install.sh --plan <options>`), sans rien lancer.
//!
//! `--update` (MLG-554) : la fenêtre de mise à jour, ouverte par le bouton
//! « Mettre à jour » de la notification (`self_update`). Pas de questions :
//! `scripts/update.sh --yes` part aussitôt dans le même terminal, ses étapes
//! annoncées par ses évènements (`plan`), celles d'install.sh qu'il lance
//! montrées comme l'avancement de l'étape « hyprdesk » (`sub`).
//!
//! Une fenêtre ordinaire, au thème de hyprdesk (couleurs, police) ; aucune
//! animation (le mouvement réduit n'a rien à retenir), surfaces opaques.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::Duration;

use iced::widget::{
    Space, button, column, container, pick_list, progress_bar, responsive, row, scrollable,
    text_input, toggler,
};
use iced::{Alignment, Border, Color, Element, Font, Length, Size, Subscription, Task};

use super::design;
use crate::i18n::text;
use crate::install_plan::{
    self as ip, Choice, Event, EventReader, Kind, Plan, Progress, State, StepState, Verdict,
};

/// Classe (app_id) de la fenêtre.
pub const APP_ID: &str = "hyprdesk-install";
/// Réponse de `hyprdesk install-wizard --probe` : install.sh y reconnaît un
/// binaire qui a l'assistant.
pub const PROBE: &str = "install-wizard 1";
/// Code de sortie quand l'assistant n'a pas pu s'ouvrir avant de rien
/// lancer : install.sh se replie sur l'assistant texte.
pub const FALLBACK: u8 = 75;

/// Le choix dont les autres dépendent (MLG-823) : modes, étapes et contrôles
/// ne sont pas les mêmes sur Kinesis et sur Hyprland.
const COMPOSITOR: &str = "compositor";

const WIDTH: f32 = 1240.0;
const HEIGHT: f32 = 720.0;

/// Largeur de la colonne des questions et des étapes, au plus et au moins,
/// quand le terminal est à côté ; il prend le reste.
const LEFT_MAX: f32 = 600.0;
const LEFT_MIN: f32 = 440.0;

/// Largeur de fenêtre sous laquelle le terminal passe sous les questions :
/// une seule colonne, à la largeur de la fenêtre.
const STACK_BELOW: f32 = 1000.0;

/// Lecteur du pseudo-terminal d'install.sh, repris une fois par l'abonnement.
static PTY_READER: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

/// install.sh dans son pseudo-terminal, et ce qu'il affiche.
struct Term {
    screen: hyprterm_vt::Screen,
    parser: hyprterm_vt::Parser,
    pty: hyprterm_pty::Pty,
}

/// Page de questions : son titre, sa phrase d'introduction, ses choix (ids
/// du modèle). Un choix du modèle qu'aucune page ne nomme va sur la
/// dernière : un choix ajouté au modèle est posé sans toucher ici.
pub struct PageDef {
    pub label: &'static str,
    pub summary: &'static str,
    pub ids: &'static [&'static str],
}

pub const PAGES: [PageDef; 6] = [
    PageDef {
        label: "Préparation",
        summary: "Le compositeur, et ce qui manque à ce poste, relevé avant toute modification.",
        ids: &[COMPOSITOR, "deps", "widget_deps", "optional_deps"],
    },
    PageDef {
        label: "Mode",
        summary: "Comment le bureau prend place sur ce poste. Dans les deux modes, il tient le dialogue de fichiers, les applications par défaut et les portails.",
        ids: &["mode"],
    },
    PageDef {
        label: "Langue et clavier",
        summary: "La langue de Kinesis et le clavier de la session, repris par l'écran de connexion.",
        ids: &["lang", "keyboard", "syskb"],
    },
    PageDef {
        label: "Applications",
        summary: "Les programmes de Kinesis, chacun avec son paquet. Cochés, ils sont installés ; décochés, le bureau marche sans eux.",
        ids: &[
            "hyprfiles",
            "hyprterm",
            "hyprperf",
            "hyprstore",
            "hyprnote",
            "hyprcalc",
            "hyprdisk",
        ],
    },
    PageDef {
        label: "Composants",
        summary: "Ce qui s'ajoute à Kinesis. Rien n'est installé sans être coché ; ce qui est déjà là est gardé.",
        ids: &["lyra", "mymfa", "hyprbars", "fingerprint"],
    },
    PageDef {
        label: "Installation",
        summary: "Démarrage et raccourcis. Les valeurs proposées conviennent à la plupart des postes.",
        ids: &["autostart", "lockkey", "polkit", "hyprpaper"],
    },
];

/// Pages tirées du plan : (rang dans [`PAGES`], ids des choix présents),
/// pages vides retirées ; chaque choix du plan y figure une fois.
pub fn pages(plan: &Plan) -> Vec<(usize, Vec<String>)> {
    let mut out: Vec<(usize, Vec<String>)> = PAGES
        .iter()
        .enumerate()
        .map(|(i, p)| {
            (
                i,
                p.ids
                    .iter()
                    .filter(|id| plan.choice(id).is_some())
                    .map(|id| id.to_string())
                    .collect(),
            )
        })
        .collect();
    let orphans: Vec<String> = plan
        .choices
        .iter()
        .filter(|c| !PAGES.iter().any(|p| p.ids.contains(&c.id.as_str())))
        .map(|c| c.id.clone())
        .collect();
    if let Some(last) = out.last_mut() {
        last.1.extend(orphans);
    }
    out.retain(|(_, ids)| !ids.is_empty());
    out
}

/// Réponses de départ : la valeur par défaut de chaque choix ; pour un enum
/// dont le défaut n'est pas proposé (mode « installation complète » sans greetd),
/// la première option proposée.
pub fn initial_answers(plan: &Plan) -> BTreeMap<String, String> {
    plan.choices
        .iter()
        .map(|c| {
            let v = if c.kind == Kind::Enum && c.state == State::Offered && !c.accepts(&c.value) {
                c.options
                    .iter()
                    .find(|o| o.state == State::Offered)
                    .map(|o| o.value.clone())
                    .unwrap_or_else(|| c.value.clone())
            } else {
                c.value.clone()
            };
            (c.id.clone(), v)
        })
        .collect()
}

/// Valeur montrée au récapitulatif.
pub fn shown_value(c: &Choice, v: &str) -> String {
    match c.state {
        State::Kept | State::Unavailable if !c.detail.is_empty() => return c.detail.clone(),
        _ => {}
    }
    match c.kind {
        Kind::Bool => {
            if v == "1" {
                crate::tr!("oui").to_string()
            } else {
                crate::tr!("non").to_string()
            }
        }
        Kind::Enum | Kind::Text => c
            .options
            .iter()
            .find(|o| o.value == v)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| v.to_string()),
    }
}

/// Ligne de commande montrée (et lancée) : `./scripts/install.sh --no-gui …`.
pub fn command_line(args: &[String]) -> String {
    let mut s = String::from("./scripts/install.sh --no-gui");
    for a in args {
        s.push(' ');
        if a.is_empty() || a.contains(|c: char| c.is_whitespace() || "'\"$`\\".contains(c)) {
            s.push('\'');
            s.push_str(&a.replace('\'', "'\\''"));
            s.push('\'');
        } else {
            s.push_str(a);
        }
    }
    s
}

/// `install.sh --plan [options]`, lu.
fn read_plan(script: &Path, args: &[String]) -> Result<Plan, String> {
    let out = std::process::Command::new(script)
        .arg("--plan")
        .args(args)
        .env("HYPRDESK_WIZARD", "0")
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| crate::tr!("{s} : {e}", s = script.display(), e = e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(crate::tr!(
            "install.sh --plan a échoué : {e}",
            e = err.lines().last().unwrap_or("").trim().to_string()
        ));
    }
    ip::parse(&String::from_utf8_lossy(&out.stdout))
}

/// Suggestion de la liste (clavier) : sa valeur, montrée par son libellé.
#[derive(Debug, Clone, PartialEq)]
struct Suggestion {
    value: String,
    label: String,
}

impl std::fmt::Display for Suggestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Page(usize),
    Summary,
    Run,
}

#[derive(Debug, Clone)]
pub enum WMsg {
    Set(String, String),
    Next,
    Back,
    Planned(Result<Vec<ip::Step>, String>),
    /// Le plan relu pour ce compositeur.
    Replanned(String, Result<Plan, String>),
    Install,
    Tick,
    Exited(i32),
    /// Sortie d'install.sh dans le pseudo-terminal.
    Output(Vec<u8>),
    /// Frappe dans le terminal (mot de passe de sudo, réponses).
    TermInput(Vec<u8>),
    TermResize(hyprterm_view::GridSize),
    TermScroll(i32),
    /// Entrée, quand aucun champ ne la prend : « Continuer », puis
    /// « Installer » au récapitulatif.
    Enter,
    Close,
    CloseRequested,
}

/// Le processus `install.sh` lancé : code de sortie transmis par `run`.
static LAUNCHED: AtomicBool = AtomicBool::new(false);
static EXIT: AtomicI32 = AtomicI32::new(0);

pub struct Wizard {
    plan: Plan,
    script: PathBuf,
    dry_run: bool,
    /// Fenêtre de mise à jour (`--update`) : la version visée, si connue.
    update: Option<Option<String>>,
    pages: Vec<(usize, Vec<String>)>,
    answers: BTreeMap<String, String>,
    /// Choix changés à la main : gardés quand le plan est relu.
    touched: BTreeSet<String>,
    /// Plan en cours de relecture : « Suivant » attend.
    replanning: bool,
    stage: Stage,
    /// Étapes des réponses (relues à l'entrée du récapitulatif) ; `None` :
    /// lecture en cours.
    steps: Option<Result<Vec<ip::Step>, String>>,
    progress: Progress,
    running: bool,
    sim: Vec<Event>,
    sim_at: usize,
    events: Option<PathBuf>,
    events_offset: u64,
    reader: EventReader,
    journal: Vec<String>,
    notice: Option<String>,
    theme: iced::Theme,
    fg: Color,
    bg: Color,
    accent: Color,
    font: Font,
    title_font: Font,
    /// Gestes root : pkexec (agent polkit en place) ou sudo au terminal.
    root: ip::Root,
    /// install.sh lancé dans son pseudo-terminal.
    term: Option<Term>,
    /// Taille du terminal à droite, connue avant le lancement.
    grid: Option<(u16, u16, f32, f32)>,
}

impl Wizard {
    /// Comment les gestes root se feront, pour le récapitulatif.
    fn root_text(&self) -> String {
        match &self.root {
            ip::Root::Pkexec(agent) => crate::tr!(
                "Les gestes root (paquets, clavier du système, écran de connexion) demandent une autorisation dans une fenêtre ({a}, par pkexec) ; Hyprbars, s'il est coché, la demande au terminal (hyprpm appelle sudo).",
                a = agent.clone()
            ),
            ip::Root::Sudo(why) => crate::tr!(
                "sudo demande votre mot de passe dans le terminal à droite de cette fenêtre (paquets, clavier du système, écran de connexion) : {r}.",
                r = why.clone()
            ),
        }
    }

    fn new(plan: Plan, script: PathBuf, dry_run: bool, cfg: &crate::config::Config) -> Self {
        let th = &cfg.general.theme;
        let font = match &cfg.general.font {
            Some(f) => Font::with_name(super::intern_font(f)),
            None => crate::fonts::DEFAULT,
        };
        Wizard {
            pages: pages(&plan),
            answers: initial_answers(&plan),
            touched: BTreeSet::new(),
            replanning: false,
            plan,
            script,
            dry_run,
            update: None,
            stage: Stage::Page(0),
            steps: None,
            progress: Progress::new(&[]),
            running: false,
            sim: Vec::new(),
            sim_at: 0,
            events: None,
            events_offset: 0,
            reader: EventReader::default(),
            journal: Vec::new(),
            notice: None,
            theme: super::make_theme(cfg),
            fg: super::color(th.fg, 1.0),
            bg: super::color(th.bg, 1.0),
            accent: super::color(th.accent, 1.0),
            font,
            title_font: Font {
                weight: iced::font::Weight::Bold,
                ..font
            },
            root: ip::Root::Sudo(String::new()),
            term: None,
            grid: None,
        }
    }

    /// Fenêtre de mise à jour : sans pages, l'avancement dès l'ouverture.
    fn set_update(&mut self, target: Option<String>) {
        self.update = Some(target);
        self.stage = Stage::Run;
    }

    fn answer(&self, id: &str) -> &str {
        self.answers.get(id).map(String::as_str).unwrap_or("")
    }

    fn args(&self) -> Result<Vec<String>, String> {
        let a: Vec<(&str, &str)> = self
            .answers
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        self.plan.args(&a)
    }

    fn plan_steps(&self) -> Task<WMsg> {
        let script = self.script.clone();
        let args = self.args();
        Task::perform(
            async move {
                let args = args?;
                tokio::task::spawn_blocking(move || read_plan(&script, &args).map(|p| p.steps))
                    .await
                    .map_err(|e| e.to_string())?
            },
            WMsg::Planned,
        )
    }

    /// Comment revenir en arrière. Avec Kinesis, rien n'est à remettre comme
    /// avant : ses fichiers et sa session sont à part.
    fn undo_text(&self) -> String {
        if self.answer(COMPOSITOR) == "kinesis" {
            crate::tr!(
                "Votre configuration Hyprland n'est pas modifiée ; marche arrière à tout moment : ./scripts/uninstall.sh. Le mode se change en relançant l'installation."
            )
            .to_string()
        } else {
            crate::tr!(
                "Sauvegarde avant toute modification ; marche arrière à tout moment : ./scripts/uninstall.sh --restore. Le mode se change en relançant l'installation."
            )
            .to_string()
        }
    }

    /// Le plan pour ce compositeur, relu par install.sh.
    fn replan(&mut self, compositor: String) -> Task<WMsg> {
        self.replanning = true;
        let script = self.script.clone();
        Task::perform(
            async move {
                let args = ["--compositor".to_string(), compositor.clone()];
                let plan = tokio::task::spawn_blocking(move || read_plan(&script, &args))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
                (compositor, plan)
            },
            |(compositor, plan)| WMsg::Replanned(compositor, plan),
        )
    }

    /// Le plan relu : ses valeurs par défaut, sauf ce qui a été changé à la
    /// main et qu'il propose encore.
    fn take_plan(&mut self, plan: Plan) {
        let mut answers = initial_answers(&plan);
        for id in &self.touched {
            if let (Some(c), Some(v)) = (plan.choice(id), self.answers.get(id))
                && c.state == State::Offered
                && c.accepts(v)
            {
                answers.insert(id.clone(), v.clone());
            }
        }
        self.pages = pages(&plan);
        self.answers = answers;
        self.plan = plan;
    }

    pub fn update(&mut self, msg: WMsg) -> Task<WMsg> {
        match msg {
            WMsg::Set(id, v) => {
                self.notice = None;
                let changed = self.answer(&id) != v;
                self.touched.insert(id.clone());
                self.answers.insert(id.clone(), v.clone());
                if id == COMPOSITOR && changed {
                    self.replan(v)
                } else {
                    Task::none()
                }
            }
            WMsg::Replanned(compositor, plan) => {
                // Changé depuis : une autre relecture est en route.
                if self.answer(COMPOSITOR) != compositor {
                    return Task::none();
                }
                self.replanning = false;
                match plan {
                    Ok(p) => self.take_plan(p),
                    // Le plan affiché reste, et le compositeur redevient le sien.
                    Err(e) => {
                        if let Some(c) = self.plan.choice(COMPOSITOR) {
                            self.answers.insert(c.id.clone(), c.value.clone());
                        }
                        self.notice = Some(e);
                    }
                }
                Task::none()
            }
            WMsg::Next if self.replanning => Task::none(),
            WMsg::Next => match self.stage {
                Stage::Page(i) => {
                    // Une réponse refusée (clavier vide…) retient la page.
                    if let Some(bad) = self.pages[i].1.iter().find(|id| {
                        self.plan.choice(id).is_some_and(|c| {
                            c.state == State::Offered && !c.accepts(self.answer(id))
                        })
                    }) {
                        let label = self.plan.choice(bad).map(|c| c.label.clone());
                        self.notice = Some(crate::tr!(
                            "Valeur refusée : {c}",
                            c = label.unwrap_or_else(|| bad.clone())
                        ));
                        return Task::none();
                    }
                    self.notice = None;
                    if i + 1 < self.pages.len() {
                        self.stage = Stage::Page(i + 1);
                        Task::none()
                    } else {
                        self.stage = Stage::Summary;
                        self.steps = None;
                        self.plan_steps()
                    }
                }
                _ => Task::none(),
            },
            WMsg::Back => {
                self.notice = None;
                self.stage = match self.stage {
                    Stage::Page(i) => Stage::Page(i.saturating_sub(1)),
                    Stage::Summary => Stage::Page(self.pages.len().saturating_sub(1)),
                    Stage::Run => Stage::Run,
                };
                Task::none()
            }
            WMsg::Planned(r) => {
                self.steps = Some(r);
                Task::none()
            }
            WMsg::Install => self.install(),
            WMsg::Tick => {
                self.tick();
                match self.term_exit() {
                    Some(code) if self.running => self.update(WMsg::Exited(code)),
                    _ => Task::none(),
                }
            }
            WMsg::Output(bytes) => {
                if let Some(t) = &mut self.term {
                    t.parser.feed(&bytes, &mut t.screen);
                    let reply = t.screen.take_response();
                    if !reply.is_empty() {
                        let _ = t.pty.write_all(&reply);
                    }
                    let _ = t.screen.take_events();
                }
                Task::none()
            }
            WMsg::TermInput(bytes) => {
                if let Some(t) = &mut self.term {
                    t.screen.scrolled_by = 0;
                    let _ = t.pty.write_all(&bytes);
                }
                Task::none()
            }
            WMsg::TermResize(g) => {
                let (cw, ch) = (g.metrics.cell_width, g.metrics.cell_height);
                self.grid = Some((g.lines, g.columns, cw, ch));
                if let Some(t) = &mut self.term {
                    t.screen.cell_width = cw.round() as usize;
                    t.screen.cell_height = ch.round() as usize;
                    t.screen.resize(g.lines as usize, g.columns as usize);
                    let _ = t.pty.resize(hyprterm_pty::Size {
                        rows: g.lines,
                        cols: g.columns,
                        pixel_width: (g.columns as f32 * cw) as u16,
                        pixel_height: (g.lines as f32 * ch) as u16,
                    });
                }
                Task::none()
            }
            WMsg::Enter => match self.stage {
                Stage::Page(_) => self.update(WMsg::Next),
                Stage::Summary if matches!(self.steps, Some(Ok(_))) && !self.running => {
                    self.update(WMsg::Install)
                }
                _ => Task::none(),
            },
            WMsg::TermScroll(n) => {
                if let Some(t) = &mut self.term {
                    let max = t.screen.history.count() as i64;
                    t.screen.scrolled_by =
                        (t.screen.scrolled_by as i64 + n as i64).clamp(0, max) as usize;
                }
                Task::none()
            }
            WMsg::Exited(code) => {
                self.tick();
                self.running = false;
                EXIT.store(code, Ordering::Relaxed);
                if self.progress.verdict.is_none() {
                    self.progress.apply(&Event::End(if code == 0 {
                        Verdict::Ok
                    } else {
                        Verdict::Failed
                    }));
                }
                Task::none()
            }
            WMsg::Close => iced::exit(),
            WMsg::CloseRequested => {
                if self.running {
                    self.notice = Some(
                        if self.update.is_some() {
                            crate::tr!("La mise à jour continue : la fenêtre se ferme à la fin.")
                        } else {
                            crate::tr!("L'installation continue : la fenêtre se ferme à la fin.")
                        }
                        .to_string(),
                    );
                    Task::none()
                } else {
                    iced::exit()
                }
            }
        }
    }

    fn install(&mut self) -> Task<WMsg> {
        if self.update.is_some() {
            return self.start_update();
        }
        let Some(Ok(steps)) = self.steps.clone() else {
            return Task::none();
        };
        let args = match self.args() {
            Ok(a) => a,
            Err(e) => {
                self.notice = Some(e);
                return Task::none();
            }
        };
        self.progress = Progress::new(&steps);
        self.stage = Stage::Run;
        self.running = true;
        self.notice = None;
        if self.dry_run {
            self.sim = ip::simulate(&steps);
            self.sim_at = 0;
            self.journal = vec![
                crate::tr!("Simulation (--dry-run) : install.sh n'est pas lancé.").to_string(),
                command_line(&args),
            ];
            return Task::none();
        }
        let mut args_all = vec!["--no-gui".to_string()];
        args_all.extend(args.iter().cloned());
        self.launch(args_all, command_line(&args));
        Task::none()
    }

    /// Mise à jour (`--update`) : update.sh sans question, ses étapes
    /// annoncées par lui-même.
    fn start_update(&mut self) -> Task<WMsg> {
        self.progress = Progress::new(&[]);
        self.stage = Stage::Run;
        self.running = true;
        self.notice = None;
        if self.dry_run {
            self.sim = update_simulation();
            self.sim_at = 0;
            self.journal =
                vec![crate::tr!("Simulation (--dry-run) : update.sh n'est pas lancé.").to_string()];
            return Task::none();
        }
        self.launch(vec!["--yes".into()], "./scripts/update.sh --yes".into());
        Task::none()
    }

    /// Lance le script (install.sh ou update.sh) dans le pseudo-terminal,
    /// ses évènements dans un fichier relu à chaque tour.
    fn launch(&mut self, args: Vec<String>, shown: String) {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let events = dir.join(format!("hyprdesk-install-{}.events", std::process::id()));
        if let Err(e) = std::fs::write(&events, b"") {
            self.running = false;
            self.notice = Some(crate::tr!("{p} : {e}", p = events.display(), e = e));
            return;
        }
        let (rows, cols, cw, ch) = self.grid.unwrap_or((24, 90, 8.0, 17.0));
        let spec = hyprterm_pty::Spawn {
            program: Some(self.script.clone()),
            args: args.into_iter().map(std::ffi::OsString::from).collect(),
            login: false,
            cwd: None,
            env: vec![
                (
                    "HYPRDESK_INSTALL_EVENTS".into(),
                    events.clone().into_os_string(),
                ),
                ("HYPRDESK_WIZARD".into(), "0".into()),
                ("HYPRDESK_ROOT_VIA".into(), self.root.via().into()),
                ("TERM".into(), "xterm-256color".into()),
                ("COLORTERM".into(), "truecolor".into()),
            ],
            env_remove: Vec::new(),
            size: hyprterm_pty::Size {
                rows,
                cols,
                pixel_width: (cols as f32 * cw) as u16,
                pixel_height: (rows as f32 * ch) as u16,
            },
        };
        let pty = match hyprterm_pty::Pty::spawn(&spec) {
            Ok(p) => p,
            Err(e) => {
                self.running = false;
                self.notice = Some(crate::tr!(
                    "{s} ne démarre pas : {e}",
                    s = self
                        .script
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    e = e
                ));
                return;
            }
        };
        if let Ok(r) = pty.reader() {
            *PTY_READER.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        }
        let mut screen = hyprterm_vt::Screen::new(rows as usize, cols as usize, 5_000);
        // Aux couleurs de la fenêtre (thème de hyprdesk), pas en noir.
        let rgb = |c: Color| {
            let [r, g, b, _] = c.into_rgba8();
            (r as u32) << 16 | (g as u32) << 8 | b as u32
        };
        screen.colors.set_configured(
            hyprterm_vt::colors::default_color_table(),
            &[
                (hyprterm_vt::colors::Dynamic::Foreground, Some(rgb(self.fg))),
                (
                    hyprterm_vt::colors::Dynamic::Background,
                    Some(rgb(self.card_bg())),
                ),
                (hyprterm_vt::colors::Dynamic::Cursor, Some(rgb(self.accent))),
            ],
        );
        screen.cell_width = cw.round() as usize;
        screen.cell_height = ch.round() as usize;
        self.term = Some(Term {
            screen,
            parser: hyprterm_vt::Parser::new(),
            pty,
        });
        LAUNCHED.store(true, Ordering::Relaxed);
        self.events = Some(events);
        self.journal = vec![shown];
    }

    /// install.sh a-t-il fini ? Son code de sortie, sans attendre.
    fn term_exit(&mut self) -> Option<i32> {
        let t = self.term.as_mut()?;
        let status = t.pty.try_wait().ok()??;
        Some(status.code().unwrap_or(1))
    }

    /// Avance l'installation montrée : un évènement simulé, ou ce que
    /// install.sh a écrit depuis la dernière lecture (évènements, journal).
    fn tick(&mut self) {
        if self.dry_run {
            if !self.running {
                return;
            }
            if let Some(e) = self.sim.get(self.sim_at).cloned() {
                if let Event::Step { title, .. } = &e {
                    self.journal
                        .push(crate::tr!("simulé : {t}", t = title.clone()).to_string());
                }
                if let Event::Sub(sub) = &e
                    && let Event::Step { title, .. } = sub.as_ref()
                {
                    self.journal
                        .push(crate::tr!("simulé : {t}", t = title.clone()).to_string());
                }
                self.progress.apply(&e);
                self.sim_at += 1;
            }
            if self.sim_at >= self.sim.len() {
                self.running = false;
            }
            return;
        }
        let Some(path) = &self.events else {
            return;
        };
        if let Ok(mut f) = std::fs::File::open(path)
            && f.seek(SeekFrom::Start(self.events_offset)).is_ok()
        {
            let mut buf = Vec::new();
            if f.read_to_end(&mut buf).is_ok() {
                self.events_offset += buf.len() as u64;
                for e in self.reader.feed(&buf) {
                    self.progress.apply(&e);
                }
            }
        }
        if let Some(log) = &self.progress.log
            && let Ok(mut f) = std::fs::File::open(log)
        {
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            let _ = f.seek(SeekFrom::Start(len.saturating_sub(16 * 1024)));
            let mut buf = Vec::new();
            if f.read_to_end(&mut buf).is_ok() {
                self.journal = ip::log_tail(&String::from_utf8_lossy(&buf), 8);
            }
        }
    }

    fn subscription(&self) -> Subscription<WMsg> {
        let close = iced::window::close_requests().map(|_| WMsg::CloseRequested);
        let keys = iced::event::listen_with(|e, status, _| match e {
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
                ..
            }) if status == iced::event::Status::Ignored => Some(WMsg::Enter),
            _ => None,
        });
        let close = Subscription::batch([close, keys]);
        let close = if self.term.is_some() {
            Subscription::batch([close, Subscription::run(pty_output)])
        } else {
            close
        };
        if self.running {
            let every = if self.dry_run { 450 } else { 250 };
            Subscription::batch([
                close,
                iced::time::every(Duration::from_millis(every)).map(|_| WMsg::Tick),
            ])
        } else {
            close
        }
    }

    // -- Vue ---------------------------------------------------------------------

    fn dim(&self) -> Color {
        design::mix(self.bg, self.fg, 0.62)
    }

    fn card_bg(&self) -> Color {
        design::mix(self.bg, self.fg, 0.05)
    }

    fn line(&self) -> Color {
        design::mix(self.bg, self.fg, 0.14)
    }

    pub fn view(&self) -> Element<'_, WMsg> {
        let content = responsive(move |size| self.view_layout(size));
        let (fg, bg) = (self.fg, self.bg);
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                text_color: Some(fg),
                ..Default::default()
            })
            .into()
    }

    /// Mise en page à la taille de la fenêtre : large, les questions (ou les
    /// étapes) à gauche et le terminal à droite ; étroite, une seule colonne,
    /// le terminal sous les questions.
    fn view_layout(&self, size: Size) -> Element<'_, WMsg> {
        let narrow = size.width < STACK_BELOW;
        let pad = if size.width < 760.0 {
            16.0
        } else if narrow {
            22.0
        } else {
            28.0
        };
        let body: Element<'_, WMsg> = match self.stage {
            Stage::Page(i) => self.view_page(i),
            Stage::Summary => self.view_summary(),
            Stage::Run => self.view_run(),
        };
        // Barre de défilement à côté du contenu, pas par-dessus les cartes.
        let scroll = scrollable(container(body).padding([4, 2]).width(Length::Fill)).spacing(6);
        if !narrow {
            let left_w = (size.width * 0.5 - pad).clamp(LEFT_MIN, LEFT_MAX);
            let left = column![
                self.view_header(false),
                scroll.height(Length::Fill),
                self.view_footer(false),
            ]
            .spacing(18)
            .width(left_w);
            return row![left, self.view_terminal(false)]
                .spacing(24)
                .padding(pad)
                .into();
        }
        // Une colonne : le terminal lancé partage la hauteur avec les
        // questions ; avant, seule la commande s'affiche, à sa hauteur.
        let scroll = scroll.height(if self.term.is_some() {
            Length::FillPortion(3)
        } else {
            Length::Fill
        });
        column![
            self.view_header(true),
            scroll,
            self.view_terminal(true),
            self.view_footer(true),
        ]
        .spacing(if size.height < 600.0 { 10 } else { 14 })
        .padding(pad)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// Le terminal d'install.sh une fois lancé ; avant, la commande que les
    /// réponses donnent et ce qui s'affichera là. `compact` (une colonne) :
    /// sous les questions, la commande à sa hauteur et le terminal sur deux
    /// cinquièmes de la hauteur.
    fn view_terminal(&self, compact: bool) -> Element<'_, WMsg> {
        let (bg, line, dim) = (self.card_bg(), self.line(), self.dim());
        let title = |t: String| text(t).size(13).font(self.title_font).color(dim);
        let body: Element<'_, WMsg> = match &self.term {
            Some(t) => {
                let view = hyprterm_view::TerminalView::new(&t.screen)
                    .appearance(hyprterm_view::Appearance {
                        font: Font::MONOSPACE,
                        size: 14.0,
                        padding: 8.0,
                        ..Default::default()
                    })
                    .on_input(WMsg::TermInput)
                    .on_resize(WMsg::TermResize)
                    .on_scroll(WMsg::TermScroll);
                column![
                    title(
                        if self.update.is_some() {
                            crate::tr!("Terminal de la mise à jour")
                        } else {
                            crate::tr!("Terminal de l'installation")
                        }
                        .to_string(),
                    ),
                    container(view)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .clip(true)
                        .style(move |_| container::Style {
                            border: Border {
                                color: line,
                                width: 1.0,
                                radius: 10.0.into(),
                            },
                            ..Default::default()
                        }),
                ]
                .spacing(8)
                .into()
            }
            None => {
                let cmd = if self.update.is_some() {
                    "./scripts/update.sh --yes".to_string()
                } else {
                    match self.args() {
                        Ok(a) => command_line(&a),
                        Err(e) => e,
                    }
                };
                let root = match self.root {
                    ip::Root::Pkexec(_) => {
                        crate::tr!("Les autorisations root s'ouvriront dans une fenêtre (pkexec).")
                    }
                    ip::Root::Sudo(_) => crate::tr!(
                        "sudo demandera votre mot de passe ici, dans le terminal de l'installation."
                    ),
                };
                column![
                    title(crate::tr!("Ce qui sera lancé").to_string()),
                    container(
                        column![
                            text(format!("$ {cmd}"))
                                .size(13)
                                .font(Font::MONOSPACE)
                                .color(self.fg),
                            Space::new().height(if compact { Length::Shrink } else { Length::Fill }),
                            text(if self.update.is_some() {
                                crate::tr!(
                                    "Le terminal de la mise à jour s'affichera ici : chaque étape, puis le bilan."
                                )
                            } else {
                                crate::tr!(
                                    "Le terminal de l'installation s'affichera ici : chaque étape, puis le bilan."
                                )
                            })
                            .size(12)
                            .font(self.font)
                            .color(dim),
                            text(root).size(12).font(self.font).color(dim),
                        ]
                        .spacing(6),
                    )
                    .padding(if compact { 12 } else { 16 })
                    .width(Length::Fill)
                    .height(if compact { Length::Shrink } else { Length::Fill })
                    .style(move |_| container::Style {
                        background: Some(bg.into()),
                        border: Border {
                            color: line,
                            width: 1.0,
                            radius: 10.0.into(),
                        },
                        ..Default::default()
                    }),
                ]
                .spacing(8)
                .into()
            }
        };
        let height = match (compact, self.term.is_some()) {
            (false, _) => Length::Fill,
            (true, true) => Length::FillPortion(2),
            (true, false) => Length::Shrink,
        };
        container(body).width(Length::Fill).height(height).into()
    }

    /// Titre de la fenêtre et, en simulation, sa pastille : côte à côte, ou
    /// la pastille dessous quand la fenêtre est étroite.
    fn title_line<'a>(
        &self,
        title: String,
        badge: Option<Element<'a, WMsg>>,
        narrow: bool,
    ) -> Element<'a, WMsg> {
        let title = text(title)
            .size(if narrow { 20 } else { 24 })
            .font(self.title_font);
        match badge {
            None => title.into(),
            Some(b) if narrow => column![title, b].spacing(6).into(),
            Some(b) => row![title, Space::new().width(Length::Fill), b]
                .spacing(12)
                .align_y(Alignment::Center)
                .into(),
        }
    }

    fn view_header(&self, narrow: bool) -> Element<'_, WMsg> {
        if let Some(target) = &self.update {
            return self.view_update_header(target.as_deref(), narrow);
        }
        let mut names: Vec<&'static str> =
            self.pages.iter().map(|(d, _)| PAGES[*d].label).collect();
        names.push("Récapitulatif");
        names.push("Avancement");
        let at = match self.stage {
            Stage::Page(i) => i,
            Stage::Summary => self.pages.len(),
            Stage::Run => self.pages.len() + 1,
        };
        let (accent, dim, line, fg) = (self.accent, self.dim(), self.line(), self.fg);
        let on_accent = design::on_accent(accent, fg, self.bg);
        let mut chips = row![].spacing(6).align_y(Alignment::Center);
        for (k, n) in names.into_iter().enumerate() {
            let current = k == at;
            chips = chips.push(
                container(text(n).size(12).font(self.font).color(if current {
                    on_accent
                } else if k < at {
                    fg
                } else {
                    dim
                }))
                .padding([4, 10])
                .style(move |_| container::Style {
                    background: current.then(|| accent.into()),
                    border: Border::default()
                        .rounded(design::SMALL_RADIUS)
                        .width(if current { 0.0 } else { 1.0 })
                        .color(line),
                    ..Default::default()
                }),
            );
        }
        let badge = self.dry_run.then(|| {
            container(
                text(crate::tr!("Simulation : rien ne sera installé"))
                    .size(12)
                    .font(self.font)
                    .color(crate::ui::tone::warning()),
            )
            .padding([4, 10])
            .style(move |_| container::Style {
                border: Border::default()
                    .rounded(design::SMALL_RADIUS)
                    .width(1.0)
                    .color(crate::ui::tone::warning()),
                ..Default::default()
            })
            .into()
        });
        let title = self.title_line(
            crate::tr!("Installation de Kinesis").to_string(),
            badge,
            narrow,
        );
        column![title, chips.wrap()]
            .spacing(if narrow { 8 } else { 12 })
            .into()
    }

    /// En-tête de la fenêtre de mise à jour : son titre, la version visée.
    fn view_update_header(&self, target: Option<&str>, narrow: bool) -> Element<'_, WMsg> {
        let badge = self.dry_run.then(|| {
            text(crate::tr!("Simulation : rien ne sera modifié"))
                .size(12)
                .font(self.font)
                .color(crate::ui::tone::warning())
                .into()
        });
        let title = self.title_line(
            crate::tr!("Mise à jour de Kinesis").to_string(),
            badge,
            narrow,
        );
        let installed = env!("CARGO_PKG_VERSION");
        let detail = match target {
            Some(v) => crate::tr!(
                "Version installée : {i} ; version disponible : {v}.",
                i = installed,
                v = v
            ),
            None => crate::tr!("Version installée : {i}.", i = installed),
        };
        column![
            title,
            text(detail).size(13).font(self.font).color(self.dim()),
        ]
        .spacing(8)
        .into()
    }

    /// Boutons du bas et avis éventuel ; fenêtre étroite, l'avis passe
    /// au-dessus des boutons pour ne pas les serrer.
    fn view_footer(&self, narrow: bool) -> Element<'_, WMsg> {
        let mut r = row![].spacing(10).align_y(Alignment::Center);
        let full = self.notice.clone().unwrap_or_default();
        let (notice, above) = if narrow && !full.is_empty() {
            (String::new(), Some(full))
        } else {
            (full, None)
        };
        match self.stage {
            Stage::Page(i) => {
                r = r.push(self.button(crate::tr!("Annuler"), Some(WMsg::Close), false));
                r = r.push(self.notice_text(notice));
                if i > 0 {
                    r = r.push(self.button(crate::tr!("Retour"), Some(WMsg::Back), false));
                }
                let next = (!self.replanning).then_some(WMsg::Next);
                r = r.push(self.button(crate::tr!("Suivant"), next, true));
            }
            Stage::Summary => {
                r = r.push(self.button(crate::tr!("Annuler"), Some(WMsg::Close), false));
                r = r.push(self.notice_text(notice));
                r = r.push(self.button(crate::tr!("Retour"), Some(WMsg::Back), false));
                let ready = matches!(self.steps, Some(Ok(_)));
                let label = if self.dry_run {
                    crate::tr!("Simuler l'installation")
                } else {
                    crate::tr!("Installer")
                };
                r = r.push(self.button(label, ready.then_some(WMsg::Install), true));
            }
            Stage::Run => {
                r = r.push(self.notice_text(notice));
                r = r.push(self.button(
                    crate::tr!("Fermer"),
                    (!self.running).then_some(WMsg::Close),
                    true,
                ));
            }
        }
        match above {
            Some(n) => column![self.notice_text(n), r].spacing(8).into(),
            None => r.into(),
        }
    }

    fn notice_text(&self, s: String) -> Element<'_, WMsg> {
        container(
            text(s)
                .size(13)
                .font(self.font)
                .color(crate::ui::tone::warning()),
        )
        .width(Length::Fill)
        .center_x(Length::Fill)
        .into()
    }

    fn button<'a>(&self, label: &'a str, msg: Option<WMsg>, primary: bool) -> Element<'a, WMsg> {
        let (accent, fg, bg, line) = (self.accent, self.fg, self.bg, self.line());
        let ink = design::on_accent(accent, fg, bg);
        button(text(label).size(14).font(self.font))
            .padding([8, 18])
            .on_press_maybe(msg)
            .style(move |_, status| {
                let hover = matches!(status, button::Status::Hovered);
                let off = matches!(status, button::Status::Disabled);
                let (back, ink) = if primary {
                    (design::mix(accent, fg, if hover { 0.12 } else { 0.0 }), ink)
                } else {
                    (design::mix(bg, fg, if hover { 0.10 } else { 0.04 }), fg)
                };
                button::Style {
                    background: Some(
                        Color {
                            a: if off { 0.4 } else { 1.0 },
                            ..back
                        }
                        .into(),
                    ),
                    text_color: Color {
                        a: if off { 0.5 } else { 1.0 },
                        ..ink
                    },
                    border: Border::default()
                        .rounded(design::SMALL_RADIUS)
                        .width(if primary { 0.0 } else { 1.0 })
                        .color(line),
                    ..Default::default()
                }
            })
            .into()
    }

    fn view_page(&self, i: usize) -> Element<'_, WMsg> {
        let (def, ids) = &self.pages[i];
        let def = &PAGES[*def];
        let mut col = column![
            text(def.label).size(20).font(self.title_font),
            text(def.summary).size(14).font(self.font).color(self.dim()),
        ]
        .spacing(10);
        for id in ids {
            if let Some(c) = self.plan.choice(id) {
                col = col.push(Space::new().height(6)).push(self.view_choice(c));
            }
        }
        col.into()
    }

    fn view_choice<'a>(&'a self, c: &'a Choice) -> Element<'a, WMsg> {
        let v = self.answer(&c.id).to_string();
        let dim = self.dim();
        let head = |c: &'a Choice| {
            let mut col = column![text(c.label.as_str()).size(15).font(self.title_font)].spacing(3);
            if !c.detail.is_empty() {
                col = col.push(text(c.detail.as_str()).size(12).font(self.font).color(dim));
            }
            col
        };
        match (c.state, c.kind) {
            (State::Kept, _) | (State::Unavailable, _) => {
                let mark = if c.state == State::Kept { "✔" } else { "–" };
                self.card(
                    row![
                        text(mark)
                            .size(15)
                            .font(self.font)
                            .color(if c.state == State::Kept {
                                crate::ui::tone::success()
                            } else {
                                dim
                            }),
                        head(c)
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center)
                    .into(),
                    false,
                )
            }
            (State::Offered, Kind::Bool) => {
                let id = c.id.clone();
                self.card(
                    row![
                        head(c).width(Length::Fill),
                        toggler(v == "1").on_toggle(move |on| {
                            WMsg::Set(id.clone(), if on { "1" } else { "0" }.into())
                        }),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center)
                    .into(),
                    false,
                )
            }
            (State::Offered, Kind::Enum) => {
                let mut col = column![head(c)].spacing(8);
                for o in &c.options {
                    let selected = o.value == v;
                    let offered = o.state == State::Offered;
                    let mut inner = column![
                        text(o.label.as_str())
                            .size(14)
                            .font(self.title_font)
                            .color(if offered { self.fg } else { dim })
                    ]
                    .spacing(3);
                    if !o.detail.is_empty() {
                        inner =
                            inner.push(text(o.detail.as_str()).size(12).font(self.font).color(dim));
                    }
                    let mark = if selected { "●" } else { "○" };
                    let body = row![
                        text(mark).size(14).font(self.font).color(if selected {
                            self.accent
                        } else {
                            dim
                        }),
                        inner.width(Length::Fill)
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center);
                    let (accent, line, back) = (self.accent, self.line(), self.card_bg());
                    let fg = self.fg;
                    col = col.push(
                        button(body)
                            .width(Length::Fill)
                            .padding([10, 14])
                            .on_press_maybe(
                                offered.then(|| WMsg::Set(c.id.clone(), o.value.clone())),
                            )
                            .style(move |_, status| {
                                let hover = matches!(status, button::Status::Hovered);
                                button::Style {
                                    background: Some(
                                        if selected {
                                            design::mix(back, accent, 0.14)
                                        } else if hover {
                                            design::mix(back, fg, 0.05)
                                        } else {
                                            back
                                        }
                                        .into(),
                                    ),
                                    text_color: fg,
                                    border: Border::default()
                                        .rounded(design::SMALL_RADIUS)
                                        .width(if selected { 2.0 } else { 1.0 })
                                        .color(if selected { accent } else { line }),
                                    ..Default::default()
                                }
                            }),
                    );
                }
                col.into()
            }
            (State::Offered, Kind::Text) => {
                let list: Vec<Suggestion> = c
                    .options
                    .iter()
                    .filter(|o| o.state == State::Offered)
                    .map(|o| Suggestion {
                        value: o.value.clone(),
                        label: o.label.clone(),
                    })
                    .collect();
                let selected = list.iter().find(|s| s.value == v).cloned();
                let (id1, id2) = (c.id.clone(), c.id.clone());
                self.card(
                    column![
                        head(c),
                        row![
                            pick_list(list, selected, move |s: Suggestion| WMsg::Set(
                                id1.clone(),
                                s.value
                            ))
                            .font(self.font)
                            .placeholder(crate::tr!("Autre disposition"))
                            .width(Length::FillPortion(3)),
                            text_input("fr:azerty", &v)
                                .font(Font::MONOSPACE)
                                .on_input(move |s| WMsg::Set(id2.clone(), s.trim().to_string()))
                                .padding(8)
                                .width(Length::FillPortion(2)),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    ]
                    .spacing(10)
                    .into(),
                    false,
                )
            }
        }
    }

    fn card<'a>(&self, content: Element<'a, WMsg>, accent: bool) -> Element<'a, WMsg> {
        let (back, line, a) = (self.card_bg(), self.line(), self.accent);
        container(content)
            .width(Length::Fill)
            .padding([12, 14])
            .style(move |_| container::Style {
                background: Some(back.into()),
                border: Border::default()
                    .rounded(design::SMALL_RADIUS)
                    .width(1.0)
                    .color(if accent { a } else { line }),
                ..Default::default()
            })
            .into()
    }

    fn view_summary(&self) -> Element<'_, WMsg> {
        let dim = self.dim();
        let mut rows = column![].spacing(6);
        for (_, ids) in &self.pages {
            for id in ids {
                let Some(c) = self.plan.choice(id) else {
                    continue;
                };
                let label = c.label.split([',', '(']).next().unwrap_or(&c.label).trim();
                rows = rows.push(
                    row![
                        text(label.to_string())
                            .size(13)
                            .font(self.font)
                            .color(dim)
                            .width(Length::FillPortion(2)),
                        text(shown_value(c, self.answer(id)))
                            .size(13)
                            .font(self.font)
                            .width(Length::FillPortion(3)),
                    ]
                    .spacing(12),
                );
            }
        }
        let steps: Element<'_, WMsg> = match &self.steps {
            None => text(crate::tr!("Lecture des étapes…"))
                .size(13)
                .font(self.font)
                .color(dim)
                .into(),
            Some(Err(e)) => text(e.clone())
                .size(13)
                .font(self.font)
                .color(crate::ui::tone::danger())
                .into(),
            Some(Ok(s)) => text(crate::tr!(
                "{n} étapes : {l}",
                n = s.len(),
                l = s
                    .iter()
                    .map(|s| s.label.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ")
            ))
            .size(13)
            .font(self.font)
            .into(),
        };
        let cmd = self.args().map(|a| command_line(&a)).unwrap_or_else(|e| e);
        let root = if self.dry_run {
            format!(
                "{} {}",
                crate::tr!("Simulation : install.sh n'est pas lancé, rien n'est modifié."),
                self.root_text()
            )
        } else {
            self.root_text()
        };
        column![
            text(crate::tr!("Récapitulatif"))
                .size(20)
                .font(self.title_font),
            self.card(rows.into(), false),
            steps,
            self.card(
                text(cmd).size(12).font(Font::MONOSPACE).color(dim).into(),
                false
            ),
            text(root).size(13).font(self.font).color(dim),
            text(self.undo_text()).size(13).font(self.font).color(dim),
        ]
        .spacing(12)
        .into()
    }

    fn view_run(&self) -> Element<'_, WMsg> {
        let dim = self.dim();
        let p = &self.progress;
        let update = self.update.is_some();
        let (headline, color) = match p.verdict {
            Some(Verdict::Ok) if update && self.dry_run => (
                crate::tr!("Simulation terminée : rien n'a été modifié.").to_string(),
                crate::ui::tone::success(),
            ),
            Some(Verdict::Ok) if update => (
                crate::tr!("Kinesis est à jour.").to_string(),
                crate::ui::tone::success(),
            ),
            Some(Verdict::Todo) if update => (
                crate::tr!("Mise à jour faite en partie : le terminal dit ce qui n'a pas pu l'être.")
                    .to_string(),
                crate::ui::tone::warning(),
            ),
            Some(Verdict::Failed) if update => (
                crate::tr!("Mise à jour arrêtée : le terminal dit pourquoi ; relancez après correction.")
                    .to_string(),
                crate::ui::tone::danger(),
            ),
            None => (
                match p.current() {
                    Some(i) => crate::tr!(
                        "Étape {n} sur {t} : {s}",
                        n = i + 1,
                        t = p.steps.len(),
                        s = p.steps[i].0.label.clone()
                    ),
                    None => crate::tr!("Démarrage…").to_string(),
                },
                self.fg,
            ),
            Some(Verdict::Ok) if self.dry_run => (
                crate::tr!("Simulation terminée : rien n'a été installé.").to_string(),
                crate::ui::tone::success(),
            ),
            Some(Verdict::Ok) => (
                crate::tr!("Kinesis est installé et fonctionne.").to_string(),
                crate::ui::tone::success(),
            ),
            Some(Verdict::Todo) => (
                crate::tr!("Kinesis est installé ; le bilan du terminal dit ce qu'il reste à faire.")
                    .to_string(),
                crate::ui::tone::warning(),
            ),
            Some(Verdict::Failed) => (
                match &p.failed_at {
                    Some(l) => crate::tr!(
                        "Installation arrêtée (install.sh, ligne {l}) : le terminal dit pourquoi ; relancez après correction.",
                        l = l.clone()
                    ),
                    None => crate::tr!(
                        "Installation arrêtée : le terminal dit pourquoi ; relancez après correction."
                    )
                    .to_string(),
                },
                crate::ui::tone::danger(),
            ),
        };
        let accent = self.accent;
        let track = self.line();
        let bar = progress_bar(0.0..=1.0, p.fraction())
            .girth(6)
            .style(move |_| iced::widget::progress_bar::Style {
                background: track.into(),
                bar: accent.into(),
                border: Border::default().rounded(3.0),
            });
        let mut list = column![].spacing(5);
        for (s, st) in &p.steps {
            let (mark, c) = match st {
                StepState::Pending => ("○", dim),
                StepState::Running => ("◐", self.accent),
                StepState::Done => ("✔", crate::ui::tone::success()),
                StepState::Failed => ("✖", crate::ui::tone::danger()),
            };
            list = list.push(
                row![
                    text(mark).size(13).font(self.font).color(c).width(18),
                    text(format!("{} {}", s.icon, s.label))
                        .size(13)
                        .font(if *st == StepState::Running {
                            self.title_font
                        } else {
                            self.font
                        })
                        .color(if *st == StepState::Pending {
                            dim
                        } else {
                            self.fg
                        }),
                ]
                .spacing(8),
            );
            if *st == StepState::Running
                && let Some(sub) = &p.sub
                && !sub.title.is_empty()
            {
                let at = if sub.total > 0 {
                    crate::tr!(
                        "étape {n} sur {t} : {s}",
                        n = sub.n,
                        t = sub.total,
                        s = sub.title.clone()
                    )
                } else {
                    sub.title.clone()
                };
                list = list.push(
                    row![
                        Space::new().width(18),
                        text(at).size(12).font(self.font).color(dim),
                    ]
                    .spacing(8),
                );
            }
        }
        let mut col = column![
            text(headline).size(18).font(self.title_font).color(color),
            bar,
            self.card(list.into(), false),
        ]
        .spacing(12);
        for w in &p.warnings {
            col = col.push(
                text(format!("⚠ {w}"))
                    .size(13)
                    .font(self.font)
                    .color(crate::ui::tone::warning()),
            );
        }
        let mut journal = column![].spacing(2);
        if let Some(l) = &p.log {
            journal = journal.push(
                text(crate::tr!("Journal complet : {l}", l = l.clone()))
                    .size(12)
                    .font(self.font)
                    .color(dim),
            );
        }
        // La sortie d'install.sh est dans le terminal à droite ; la
        // simulation n'en a pas : ses lignes restent ici.
        if self.dry_run {
            for l in &self.journal {
                journal = journal.push(text(l.as_str()).size(12).font(Font::MONOSPACE).color(dim));
            }
        }
        if !self.dry_run && self.running {
            journal = journal.push(
                text(match self.root {
                    ip::Root::Pkexec(_) => {
                        crate::tr!("Les autorisations root s'ouvrent dans une fenêtre (pkexec).")
                    }
                    ip::Root::Sudo(_) => crate::tr!(
                        "Les gestes root demandent votre mot de passe dans le terminal de l'installation : cliquez-y et tapez-le."
                    ),
                })
                .size(12)
                .font(self.font)
                .color(crate::ui::tone::warning()),
            );
        }
        // Rien à dire (installation finie, sans journal) : pas de carte vide.
        let said = p.log.is_some()
            || (self.dry_run && !self.journal.is_empty())
            || (!self.dry_run && self.running);
        if !said {
            return col.into();
        }
        col.push(self.card(journal.into(), false)).into()
    }
}

/// Sortie d'install.sh, lue dans un fil à part et regroupée sur quelques
/// millisecondes (un écran redessiné au plus ~60 fois par seconde).
fn pty_output() -> impl iced::futures::Stream<Item = WMsg> {
    use iced::futures::SinkExt;
    iced::stream::channel(32, async |mut out| {
        let Some(mut file) = PTY_READER.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(32);
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 32 * 1024];
            loop {
                match file.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.blocking_send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        while let Some(mut chunk) = rx.recv().await {
            let deadline = tokio::time::Instant::now() + Duration::from_millis(16);
            while let Ok(Some(more)) = tokio::time::timeout_at(deadline, rx.recv()).await {
                chunk.extend_from_slice(&more);
            }
            if out.send(WMsg::Output(chunk)).await.is_err() {
                return;
            }
        }
    })
}

/// Évènements d'une mise à jour simulée (`--update --dry-run`) : relevé,
/// récupération, hyprdesk (install.sh et ses étapes), LYRA, puis une fin
/// réussie ; rien n'est lancé.
pub fn update_simulation() -> Vec<Event> {
    let mut lines: Vec<String> = vec![
        "plan\tupdate-check\t🔎\tCe qui a changé".into(),
        "step\tupdate-check\t1\t0\tCe qui a changé".into(),
        "plan\tupdate-pull\t⬇\tRécupération".into(),
        "plan\tupdate-hyprdesk\t📦\tKinesis".into(),
        "plan\tupdate-lyra\t🤖\tLYRA".into(),
        "step\tupdate-pull\t2\t0\tRécupération".into(),
        "step\tupdate-hyprdesk\t3\t0\tKinesis".into(),
    ];
    let sub = sample_plan().steps;
    let total = sub.len();
    for (i, st) in sub.iter().enumerate() {
        lines.push(format!("sub\tstep\t\t{}\t{total}\t{}", i + 1, st.label));
    }
    lines.push("sub\tend\tok".into());
    lines.push("step\tupdate-lyra\t4\t0\tLYRA".into());
    lines.push("end\tok".into());
    lines.iter().filter_map(|l| ip::parse_event(l)).collect()
}

// -- Aperçu --------------------------------------------------------------------------

fn sample_plan() -> Plan {
    let lines = [
        "plan\t1",
        "choice\tcompositor\tenum\toffered\tkinesis\t--compositor\tCompositeur\tce qui affiche les fenêtres ; les deux peuvent être installés, chacun sa session",
        "option\tcompositor\tkinesis\toffered\tKinesis\tinstallé avec le bureau, sans rien demander d'autre (recommandé)",
        "option\tcompositor\thyprland\toffered\tHyprland\tHyprland 0.57 ou plus requis : absent, à installer d'abord",
        "choice\tmode\tenum\toffered\tfull\t--mode\tMode d'installation\tchangeable en relançant l'installation",
        "option\tmode\tfull\toffered\tInstallation complète\técran de connexion Kinesis (greetd) et ses entrées de session ; il ouvre « kinesis_desktop » ; remplace GDM",
        "option\tmode\thyprland\toffered\tDans la session courante\tvotre gestionnaire de connexion et votre session restent ; la session « kinesis_desktop » s'ajoute à la liste",
        "choice\tdeps\tbool\toffered\t1\t|--no-deps\tInstaller les prérequis manquants (paquets, Rust récente)\tmanquants : base-devel, wayland",
        "choice\toptional_deps\tenum\toffered\task\t--optional-deps\tDépendances facultatives absentes (veille, captures, Bluetooth…)\tabsentes : hypridle, grim",
        "option\toptional_deps\task\toffered\tProposées à leur étape\t",
        "option\toptional_deps\tall\toffered\tToutes installées\t",
        "option\toptional_deps\tnone\toffered\tLaissées de côté\t",
        "choice\tlang\tenum\toffered\tfr\t--lang\tLangue\t",
        "option\tlang\tfr\toffered\tFrançais\t",
        "option\tlang\ten\toffered\tEnglish\t",
        "choice\tkeyboard\ttext\toffered\tfr\t--keyboard\tClavier de la session (et de l'écran de connexion)\tdisposition[:variante] xkb, ex. pt, de:nodeadkeys",
        "option\tkeyboard\tfr\toffered\tFrançais (AZERTY)\t",
        "choice\thyprfiles\tbool\toffered\t1\t--hyprfiles|--no-hyprfiles\tHyprFiles, le gestionnaire de fichiers\tpaquet hyprfiles",
        "choice\thyprterm\tbool\toffered\t1\t--hyprterm|--no-hyprterm\tHyprTerm, le terminal\tpaquet hyprterm",
        "choice\thyprperf\tbool\toffered\t1\t--hyprperf|--no-hyprperf\tHyprPerf, le moniteur système\tpaquet hyprperf",
        "choice\thyprstore\tbool\toffered\t1\t--hyprstore|--no-hyprstore\tHyprStore, le centre logiciel\tpaquet hyprstore",
        "choice\thyprnote\tbool\toffered\t1\t--hyprnote|--no-hyprnote\tHyprNote, le bloc-notes\tpaquet hyprnote",
        "choice\thyprcalc\tbool\toffered\t1\t--hyprcalc|--no-hyprcalc\tHyprCalc, la calculatrice\tpaquet hyprcalc",
        "choice\thyprdisk\tbool\toffered\t1\t--hyprdisk|--no-hyprdisk\tHyprDisk, l'analyseur de disques\tpaquet hyprdisk",
        "choice\tlyra\tbool\tkept\t1\t--lyra|--no-lyra\tLYRA, l'assistante IA\tdéjà installée",
        "choice\tmymfa\tbool\toffered\t0\t--mymfa|--no-mymfa\tmyMFA, le trousseau (mots de passe, codes 2FA)\tdépôt public GitHub",
        "choice\tfingerprint\tbool\tunavailable\t0\t--fingerprint|--no-fingerprint\tDéverrouiller au doigt\taucun lecteur détecté",
        "step\tpreflight\t🔎\tContrôles préalables",
        "step\trelease\t🏷\tRelease",
        "step\tbinary\t📥\tBinaire",
        "step\tsession\t🖥\tSession",
        "step\tconfig\t🛠\tConfiguration",
        "step\toptional\t🩺\tDépendances facultatives",
        "step\tservice\t🔁\tService systemd utilisateur",
        "step\tgreeter\t🚪\tÉcran de connexion",
    ];
    ip::parse(&lines.join("\n")).unwrap_or_default()
}

fn preview_state(running: bool) -> Wizard {
    let plan = sample_plan();
    let steps = plan.steps.clone();
    let mut w = Wizard::new(
        plan,
        PathBuf::from("scripts/install.sh"),
        false,
        &crate::config::Config::default(),
    );
    w.root = ip::Root::Pkexec(crate::companion::POLKIT.into());
    if running {
        w.steps = Some(Ok(steps.clone()));
        w.progress = Progress::new(&steps);
        w.stage = Stage::Run;
        w.running = true;
        for e in [
            "log\t~/.local/state/hyprdesk/install-20261128-2112.log",
            "step\tpreflight\t1\t8\tContrôles préalables",
            "step\tbinary\t3\t8\tBinaire",
            "warn\tpas de lecteur d'empreintes : déverrouillage au mot de passe",
            "step\tconfig\t5\t8\tConfiguration",
        ] {
            if let Some(e) = ip::parse_event(e) {
                w.progress.apply(&e);
            }
        }
        w.journal = vec![
            "✔ configuration de départ".into(),
            "✔ définitions pour l'éditeur (stubs Lua)".into(),
            "⠙ configuration vérifiée".into(),
        ];
    }
    w
}

/// Vue d'exemple pour `hyprdesk preview` (scènes « installation » et
/// « installation-avancement ») : la fenêtre posée au centre.
pub fn preview_view(running: bool) -> Element<'static, WMsg> {
    static PAGE: std::sync::OnceLock<Wizard> = std::sync::OnceLock::new();
    static RUN: std::sync::OnceLock<Wizard> = std::sync::OnceLock::new();
    let w = if running {
        RUN.get_or_init(|| preview_state(true))
    } else {
        PAGE.get_or_init(|| preview_state(false))
    };
    let line = w.line();
    container(
        container(w.view())
            .width(WIDTH)
            .height(HEIGHT)
            .style(move |_| container::Style {
                border: Border::default()
                    .rounded(design::SMALL_RADIUS)
                    .width(1.0)
                    .color(line),
                shadow: iced::Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                    offset: iced::Vector::new(0.0, 12.0),
                    blur_radius: 40.0,
                },
                ..Default::default()
            }),
    )
    .center(Length::Fill)
    .into()
}

// -- Point d'entrée ------------------------------------------------------------------

/// `hyprdesk install-wizard [--script-dir <dépôt>] [--dry-run] [--update
/// [--target <version>]] | --probe`.
pub fn cli(config_path: &Path, args: &[String]) -> std::process::ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut dry_run = false;
    let mut update: Option<Option<String>> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--probe" => {
                println!("{PROBE}");
                return std::process::ExitCode::SUCCESS;
            }
            "--dry-run" => dry_run = true,
            "--update" => {
                update.get_or_insert(None);
            }
            "--target" => match it.next() {
                Some(v) => update = Some(Some(v.clone())),
                None => return usage(),
            },
            "--script-dir" => match it.next() {
                Some(d) => dir = Some(PathBuf::from(d)),
                None => return usage(),
            },
            _ => return usage(),
        }
    }
    let dir = dir.unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let script = dir.join(if update.is_some() {
        "scripts/update.sh"
    } else {
        "scripts/install.sh"
    });
    if !script.is_file() {
        eprintln!(
            "{}",
            crate::tr!(
                "hyprdesk install-wizard : {s} introuvable (--script-dir <dépôt du bureau>)",
                s = script.display()
            )
        );
        return std::process::ExitCode::from(2);
    }
    // La mise à jour n'a pas de questions : pas de plan à lire.
    let plan = if update.is_some() {
        Ok(Plan::default())
    } else {
        read_plan(&script, &[])
    };
    let plan = match plan {
        Ok(p) if update.is_some() || !p.choices.is_empty() => p,
        Ok(_) => {
            eprintln!(
                "{}",
                crate::tr!("hyprdesk install-wizard : plan d'installation vide")
            );
            return std::process::ExitCode::from(FALLBACK);
        }
        Err(e) => {
            eprintln!("{}", crate::tr!("hyprdesk install-wizard : {e}", e = e));
            return std::process::ExitCode::from(FALLBACK);
        }
    };
    let cfg = crate::config::lua::load_settings_only(config_path).unwrap_or_default();
    let has_pkexec = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join("pkexec").is_file()))
        .unwrap_or(false);
    let root = ip::root_method(ip::polkit_agent(), has_pkexec);
    let is_update = update.is_some();
    let r = iced::application(
        move || {
            let mut w = Wizard::new(plan.clone(), script.clone(), dry_run, &cfg);
            w.root = root.clone();
            // La mise à jour part aussitôt (demandée depuis la notification) ;
            // pas de pages de questions, même au premier dessin.
            let start = if let Some(target) = update.clone() {
                w.set_update(target);
                Task::done(WMsg::Install)
            } else {
                Task::none()
            };
            (w, start)
        },
        Wizard::update,
        Wizard::view,
    )
    .settings(iced::Settings {
        fonts: crate::fonts::bundled(),
        default_font: crate::fonts::DEFAULT,
        ..Default::default()
    })
    .title(|w: &Wizard| {
        if w.update.is_some() {
            crate::i18n::tr("Mise à jour de Kinesis").to_string()
        } else {
            crate::i18n::tr("Installation de Kinesis").to_string()
        }
    })
    .window(iced::window::Settings {
        size: iced::Size::new(WIDTH, HEIGHT),
        min_size: Some(iced::Size::new(640.0, 480.0)),
        exit_on_close_request: false,
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .theme(|w: &Wizard| w.theme.clone())
    .subscription(Wizard::subscription)
    .run();
    let launched = LAUNCHED.load(Ordering::Relaxed);
    match r {
        _ if launched => {
            std::process::ExitCode::from(EXIT.load(Ordering::Relaxed).clamp(0, 255) as u8)
        }
        Ok(()) => {
            if !dry_run && !is_update {
                println!(
                    "{}",
                    crate::tr!("Installation annulée : rien n'a été modifié.")
                );
            }
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}", crate::tr!("hyprdesk install-wizard : {e}", e = e));
            std::process::ExitCode::from(FALLBACK)
        }
    }
}

fn usage() -> std::process::ExitCode {
    eprintln!(
        "{}",
        crate::tr!(
            "usage : hyprdesk install-wizard [--script-dir <dépôt>] [--dry-run] [--update [--target <version>]] | --probe"
        )
    );
    std::process::ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Plan {
        sample_plan()
    }

    #[test]
    fn plan_d_apercu_lisible() {
        let p = plan();
        assert_eq!(p.choices.len(), 16);
        assert_eq!(p.steps.len(), 8);
    }

    #[test]
    fn chaque_choix_sur_une_page() {
        let mut p = plan();
        // Un choix que les pages ne nomment pas : sur la dernière.
        p.choices.push(Choice {
            id: "futur".into(),
            kind: Kind::Bool,
            state: State::Offered,
            value: "0".into(),
            arg: "--futur|".into(),
            label: "Futur".into(),
            detail: String::new(),
            options: Vec::new(),
        });
        let pg = pages(&p);
        let all: Vec<&String> = pg.iter().flat_map(|(_, ids)| ids).collect();
        assert_eq!(all.len(), p.choices.len());
        for c in &p.choices {
            assert_eq!(all.iter().filter(|id| ***id == c.id).count(), 1, "{}", c.id);
        }
        // Les dépendances dès la première page, avec le compositeur dont elles
        // dépendent.
        assert_eq!(pg[0].1, ["compositor", "deps", "optional_deps"]);
        assert_eq!(pg[1].1, ["mode"]);
        assert_eq!(pg.last().unwrap().1, ["futur"]);
        // Sans choix des réglages ni futur : la page « Installation » disparaît.
        let p = plan();
        let pg = pages(&p);
        assert_eq!(pg.len(), 5);
        assert!(pg.iter().all(|(_, ids)| !ids.is_empty()));
    }

    #[test]
    fn reponses_de_depart() {
        let mut p = plan();
        let a = initial_answers(&p);
        assert_eq!(a["mode"], "full");
        assert_eq!(a["lyra"], "1");
        // Installation complète indisponible : « dans la session courante » d'office.
        let m = p.choices.iter_mut().find(|c| c.id == "mode").unwrap();
        m.options[0].state = State::Unavailable;
        let a = initial_answers(&p);
        assert_eq!(a["mode"], "hyprland");
        let pairs: Vec<(&str, &str)> = a.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let args = p.args(&pairs).unwrap();
        assert_eq!(
            &args[..4],
            ["--compositor", "kinesis", "--mode", "hyprland"]
        );
        // LYRA gardée (kept) : aucune option ; myMFA non : --no-mymfa.
        assert!(!args.iter().any(|a| a.contains("lyra")));
        assert!(args.iter().any(|a| a == "--no-mymfa"));
    }

    #[test]
    fn valeurs_du_recapitulatif() {
        let p = plan();
        let mode = p.choice("mode").unwrap();
        assert_eq!(shown_value(mode, "hyprland"), "Dans la session courante");
        assert_eq!(
            shown_value(p.choice("lyra").unwrap(), "1"),
            "déjà installée"
        );
        assert_eq!(
            shown_value(p.choice("fingerprint").unwrap(), "0"),
            "aucun lecteur détecté"
        );
        assert_eq!(shown_value(p.choice("mymfa").unwrap(), "1"), "oui");
        assert_eq!(shown_value(p.choice("keyboard").unwrap(), "de"), "de");
    }

    /// Changer de compositeur relit le plan ; ce qui a été réglé à la main
    /// reste, le reste suit le nouveau plan (MLG-823).
    #[test]
    fn compositeur_change_le_plan() {
        let mut w = preview_state(false);
        assert_eq!(w.answer("compositor"), "kinesis");
        let _ = w.update(WMsg::Set("mymfa".into(), "1".into()));
        // Le même : rien à relire.
        let _ = w.update(WMsg::Set("compositor".into(), "kinesis".into()));
        assert!(!w.replanning);
        let _ = w.update(WMsg::Set("compositor".into(), "hyprland".into()));
        assert!(w.replanning);
        // « Suivant » attend le nouveau plan.
        let _ = w.update(WMsg::Next);
        assert_eq!(w.stage, Stage::Page(0));
        let mut p = plan();
        p.choices
            .iter_mut()
            .find(|c| c.id == "compositor")
            .unwrap()
            .value = "hyprland".into();
        p.choices.iter_mut().find(|c| c.id == "mode").unwrap().value = "hyprland".into();
        // Une réponse tardive pour l'autre choix ne compte pas.
        let _ = w.update(WMsg::Replanned("kinesis".into(), Ok(plan())));
        assert!(w.replanning);
        let _ = w.update(WMsg::Replanned("hyprland".into(), Ok(p)));
        assert!(!w.replanning);
        assert_eq!(w.answer("compositor"), "hyprland");
        assert_eq!(w.answer("mode"), "hyprland");
        assert_eq!(w.answer("mymfa"), "1");
        let args = w.args().unwrap();
        assert_eq!(&args[..2], ["--compositor", "hyprland"]);
        // Relecture en échec : le compositeur du plan affiché revient, dit.
        let _ = w.update(WMsg::Set("compositor".into(), "kinesis".into()));
        let _ = w.update(WMsg::Replanned("kinesis".into(), Err("panne".into())));
        assert_eq!(w.answer("compositor"), "hyprland");
        assert_eq!(w.notice.as_deref(), Some("panne"));
        assert!(!w.replanning);
    }

    #[test]
    fn ligne_de_commande() {
        let a: Vec<String> = ["--mode", "full", "--keyboard", "fr:oss"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            command_line(&a),
            "./scripts/install.sh --no-gui --mode full --keyboard fr:oss"
        );
        assert_eq!(
            command_line(&["a b".into(), "it's".into()]),
            "./scripts/install.sh --no-gui 'a b' 'it'\\''s'"
        );
    }

    #[test]
    fn parcours_simule() {
        let mut w = preview_state(false);
        w.dry_run = true;
        // Toutes les pages, puis le récapitulatif.
        for _ in 0..w.pages.len() {
            let _ = w.update(WMsg::Next);
        }
        assert_eq!(w.stage, Stage::Summary);
        // Clavier vide refusé : la page reste.
        let _ = w.update(WMsg::Back);
        let _ = w.update(WMsg::Back);
        let _ = w.update(WMsg::Back);
        assert_eq!(w.stage, Stage::Page(2));
        let _ = w.update(WMsg::Set("keyboard".into(), String::new()));
        let _ = w.update(WMsg::Next);
        assert_eq!(w.stage, Stage::Page(2));
        assert!(w.notice.is_some());
        let _ = w.update(WMsg::Set("keyboard".into(), "de".into()));
        let _ = w.update(WMsg::Next);
        let _ = w.update(WMsg::Next);
        let _ = w.update(WMsg::Next);
        assert_eq!(w.stage, Stage::Summary);
        // Étapes relues (ici : celles du plan d'exemple), puis simulation.
        let steps = w.plan.steps.clone();
        let _ = w.update(WMsg::Planned(Ok(steps.clone())));
        let _ = w.update(WMsg::Install);
        assert_eq!(w.stage, Stage::Run);
        assert!(w.running);
        assert!(w.journal[1].contains("--keyboard de"));
        for _ in 0..=steps.len() {
            let _ = w.update(WMsg::Tick);
        }
        assert!(!w.running);
        assert_eq!(w.progress.verdict, Some(Verdict::Ok));
        assert!(!LAUNCHED.load(Ordering::Relaxed), "rien n'est lancé");
    }

    /// Fenêtre de mise à jour simulée (MLG-554) : pas de pages, l'avancement
    /// tout de suite ; étapes d'update.sh, celles d'install.sh en sous-étapes.
    #[test]
    fn mise_a_jour_simulee() {
        let mut w = Wizard::new(
            Plan::default(),
            PathBuf::from("scripts/update.sh"),
            true,
            &crate::config::Config::default(),
        );
        w.set_update(Some("9.9.9".into()));
        // Premier dessin avant le lancement : rien à indexer dans les pages.
        let _ = w.view();
        let _ = w.update(WMsg::Install);
        let _ = w.view();
        assert_eq!(w.stage, Stage::Run);
        assert!(w.running);
        let n = update_simulation().len();
        for _ in 0..n {
            let _ = w.update(WMsg::Tick);
        }
        assert!(!w.running);
        assert_eq!(w.progress.verdict, Some(Verdict::Ok));
        let ids: Vec<&str> = w
            .progress
            .steps
            .iter()
            .map(|(s, _)| s.id.as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "update-check",
                "update-pull",
                "update-hyprdesk",
                "update-lyra"
            ]
        );
        assert!(
            w.progress
                .steps
                .iter()
                .all(|(_, st)| *st == StepState::Done)
        );
        assert!(w.journal.iter().any(|l| l.contains("Binaire")));
        assert!(!LAUNCHED.load(Ordering::Relaxed), "rien n'est lancé");
    }
}
