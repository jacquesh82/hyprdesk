//! Paquet intégré « À propos » : version de hyprdesk, système, Hyprland,
//! LYRA, fichiers de configuration, dépendances et thème SmartUI, avec de
//! quoi copier ces informations (rapport de bogue) ou ouvrir le dépôt ; mise
//! à jour de hyprdesk depuis son dépôt cloné (MLG-506, `crate::self_update`).
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use crate::i18n::text;
use iced::widget::{Space, button, column, container, pick_list, radio, row};
use iced::{Alignment, Color, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "about",
    label: "À propos",
    icon: "help-about",
    summary: "Version de hyprdesk, système, Hyprland et LYRA, fichiers de configuration.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::About(m)))
}

/// Ce qui se lit hors du fil de l'interface.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub os: String,
    pub kernel: String,
    pub hyprland: String,
    pub lyra: Option<String>,
    pub deps: (usize, usize),
    pub smartui_icons: usize,
    /// Fichiers Lua de ~/.config/hypr : (nom, généré par hyprdesk).
    pub files: Vec<(String, bool)>,
    /// Les réglages du bureau sont dans `kinesis.db`.
    pub base: bool,
    /// Lignes de hyprland.lua reprises par hyprdesk (`-- [hyprdesk]`).
    pub adopted: usize,
    /// Historique : nombre d'instantanés, et le plus récent (date, motif).
    pub history: (usize, Option<String>),
    /// Mode d'installation et écran de connexion (MLG-423).
    pub install: String,
}

#[derive(Default)]
pub struct State {
    pub facts: Option<Facts>,
    pub copied: bool,
    /// « Configuration par défaut » cliqué une fois : attend la confirmation.
    pub confirm_reset: bool,
    /// Compte rendu de la remise par défaut.
    pub reset: Option<Result<String, String>>,
    /// Mise à jour de hyprdesk : dépôt cloné et dernier relevé (MLG-506).
    pub update: Option<crate::self_update::Status>,
    /// Relevé des releases en cours.
    pub checking: bool,
    /// Échec de l'ouverture du terminal de la mise à jour.
    pub update_error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Facts(Facts),
    Copy,
    Copied,
    OpenRepo,
    /// Ouvre ~/.config/hypr dans le gestionnaire de fichiers.
    OpenConfigDir,
    /// Va à Général → Historique.
    History,
    /// Remise à la configuration par défaut (deux clics).
    Reset,
    ResetCancel,
    ResetDone(Result<String, String>),
    /// Mise à jour de hyprdesk : état relu, ou relevé terminé.
    UpdateStatus(crate::self_update::Status),
    /// Relève la dernière release maintenant.
    UpdateCheck,
    /// Ouvre la fenêtre de la mise à jour (MLG-554).
    UpdateRun,
    /// Ouvre la page de la release.
    UpdateNotes,
    UpdateMode(crate::self_update::Mode),
    UpdateHours(Every),
}

/// Intervalle entre deux relevés, tel que la liste le montre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Every(pub u32, String);

impl std::fmt::Display for Every {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

impl Every {
    fn new(h: u32) -> Self {
        let label = match h {
            24 => crate::i18n::tr("Chaque jour").to_string(),
            168 => crate::i18n::tr("Chaque semaine").to_string(),
            h if h % 24 == 0 => crate::tr!("Tous les {n} jours", n = h / 24),
            h => crate::tr!("Toutes les {n} heures", n = h),
        };
        Every(h, label)
    }
}

/// Intervalles proposés, et la valeur réglée si elle n'en est pas.
fn intervals(current: u32) -> (Vec<Every>, Every) {
    let mut v = vec![6, 12, 24, 72, 168];
    if !v.contains(&current) {
        v.push(current);
        v.sort_unstable();
    }
    (v.into_iter().map(Every::new).collect(), Every::new(current))
}

/// Nom d'un mode dans Réglages (clé du catalogue).
fn mode_label(m: crate::self_update::Mode) -> &'static str {
    use crate::self_update::Mode;
    match m {
        Mode::Notify => "Me prévenir (recommandé)",
        Mode::Install => "Installer d'elle-même",
        Mode::Off => "Ne pas vérifier",
    }
}

/// Ce que fait le mode choisi (clé du catalogue).
fn mode_detail(m: crate::self_update::Mode) -> &'static str {
    use crate::self_update::Mode;
    match m {
        Mode::Notify => {
            "Une notification quand une nouvelle version paraît sur GitHub ; « Mettre à jour » ouvre la fenêtre de la mise à jour, qui en montre l'avancement et le bilan."
        }
        Mode::Install => {
            "La nouvelle version s'installe seule, en arrière-plan, une fois sa signature vérifiée (cosign) : le mot de passe administrateur peut être demandé, et hyprdesk redémarre à la fin. Le compte rendu arrive en notification."
        }
        Mode::Off => {
            "Aucun relevé : « Vérifier maintenant » et ./scripts/update.sh restent disponibles."
        }
    }
}

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// Chemin affiché, le dossier personnel abrégé en `~` (rien de personnel
/// dans une capture ou un rapport de bogue).
fn tilde(p: impl AsRef<std::path::Path>) -> String {
    let p = p.as_ref();
    match std::env::var_os("HOME").map(std::path::PathBuf::from) {
        Some(h) if !h.as_os_str().is_empty() => match p.strip_prefix(&h) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => p.display().to_string(),
        },
        _ => p.display().to_string(),
    }
}

pub fn load(config_path: std::path::PathBuf) -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(move || facts(&config_path))
                .await
                .unwrap_or_default()
        },
        |f| wrap(Msg::Facts(f)),
    )
    .chain(Task::perform(
        async {
            tokio::task::spawn_blocking(crate::self_update::status)
                .await
                .unwrap_or_default()
        },
        |s| wrap(Msg::UpdateStatus(s)),
    ))
}

fn facts(config_path: &std::path::Path) -> Facts {
    let dir = config_path.parent().unwrap_or(std::path::Path::new("."));
    let mut files: Vec<(String, bool)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "lua"))
        .filter(|e| !e.file_name().to_string_lossy().ends_with(".meta.lua"))
        .map(|e| {
            let generated =
                std::fs::read_to_string(e.path()).is_ok_and(|s| crate::hyprsrc::generated(&s));
            (e.file_name().to_string_lossy().to_string(), generated)
        })
        .collect();
    files.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    let base = crate::config::depot::dans_la_base(config_path);
    if base {
        files.insert(0, ("kinesis.db".into(), true));
    }
    let adopted = std::fs::read_to_string(dir.join(crate::compositeur::fichier()))
        .map(|s| {
            s.lines()
                .filter(|l| l.trim_start().starts_with(crate::adopt::MARK.trim_end()))
                .count()
        })
        .unwrap_or(0);
    let snaps = crate::history::list();
    let history = (
        snaps.len(),
        snaps.first().map(|s| {
            format!(
                "{} · {}",
                s.time().format("%d/%m %H:%M"),
                crate::history::reason_label(&s.reason)
            )
        }),
    );
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .map(|v| v.trim_matches('"').to_string())
        })
        .unwrap_or_default();
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let hyprland = hyprpanel_core::ipc::query_json("version")
        .ok()
        .and_then(|v| version_du_compositeur(&v))
        .unwrap_or_default();
    let list = crate::doctor::cached();
    let deps = (
        list.iter().filter(|s| s.found.is_some()).count(),
        list.len(),
    );
    let smartui_icons = std::fs::read_dir(crate::smartui::theme_dir().join("scalable/apps"))
        .map(|d| d.flatten().count())
        .unwrap_or(0);
    let mode = crate::config::lua::load_settings_only(config_path)
        .map(|c| c.general.install_mode)
        .unwrap_or_default();
    Facts {
        install: crate::install_plan::summary(&crate::install_plan::installed(&mode)),
        os,
        kernel,
        hyprland,
        lyra: crate::assistant::lyra().map(tilde),
        deps,
        smartui_icons,
        files,
        base,
        adopted,
        history,
    }
}

/// La version du compositeur, dans sa réponse à `version`. Kinesis y donne
/// celle de Hyprland qu'il imite, et la sienne dans `commit_message`.
fn version_du_compositeur(v: &serde_json::Value) -> Option<String> {
    if v["branch"].as_str() == Some("kinesis")
        && let Some(n) = v["commit_message"]
            .as_str()
            .and_then(|m| m.strip_prefix("Kinesis "))
    {
        return Some(n.to_string());
    }
    let tag = v["tag"].as_str().or(v["version"].as_str())?.to_string();
    let commit: String = v["commit"].as_str().unwrap_or("").chars().take(7).collect();
    Some(if commit.is_empty() {
        tag
    } else {
        format!("{tag} ({commit})")
    })
}

impl App {
    /// Les informations, en texte (copiées pour un rapport de bogue).
    fn about_text(&self, f: &Facts) -> String {
        let unknown = crate::i18n::tr("inconnu");
        let or = |s: &str| {
            if s.is_empty() {
                unknown.to_string()
            } else {
                s.to_string()
            }
        };
        let (config, settings) = if f.base {
            let base = self.config_path.with_file_name("kinesis.db");
            (base.clone(), base)
        } else {
            let settings = crate::config::lua::settings_path(&self.config_path);
            (self.config_path.clone(), settings)
        };
        [
            format!(
                "hyprdesk {} ({})",
                env!("CARGO_PKG_VERSION"),
                if cfg!(debug_assertions) {
                    "debug"
                } else {
                    "release"
                }
            ),
            format!("{} : {}", crate::i18n::tr("Système"), or(&f.os)),
            format!("{} : {}", crate::i18n::tr("Noyau"), or(&f.kernel)),
            format!(
                "{} : {}",
                crate::compositeur::actuel().nom(),
                or(&f.hyprland)
            ),
            format!("{} : {}", crate::i18n::tr("Installation"), or(&f.install)),
            format!(
                "LYRA : {}",
                f.lyra
                    .clone()
                    .unwrap_or_else(|| crate::i18n::tr("absente").to_string())
            ),
            format!("{} : {}", crate::i18n::tr("Configuration"), tilde(&config)),
            format!("{} : {}", crate::i18n::tr("Réglages"), tilde(&settings)),
            crate::tr!(
                "Dépendances : {n}/{m} présentes",
                n = f.deps.0.to_string(),
                m = f.deps.1.to_string()
            ),
            crate::tr!(
                "Thème SmartUI : {n} icône(s), {dir}",
                n = f.smartui_icons.to_string(),
                dir = tilde(crate::smartui::theme_dir())
            ),
            crate::tr!(
                "Rendu : {r}",
                r = crate::render::running_summary()
                    .unwrap_or_else(|| crate::i18n::tr("pas encore relevé").to_string())
            ),
            // Sans objet là où la configuration n'est pas un fichier Lua.
            if crate::compositeur::actuel().menage() {
                crate::tr!(
                    "hyprland.lua : {n} ligne(s) reprise(s) par hyprdesk",
                    n = f.adopted.to_string()
                )
            } else {
                String::new()
            },
            crate::tr!(
                "Historique : {n} instantané(s){last}",
                n = f.history.0.to_string(),
                last = f
                    .history
                    .1
                    .as_ref()
                    .map(|l| crate::tr!(", le dernier : {l}", l = l))
                    .unwrap_or_default()
            ),
        ]
        .into_iter()
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
    }

    pub(in crate::ui) fn about_page(&self) -> Element<'_, UiMsg> {
        let Some(p) = &self.panel else {
            return text("").into();
        };
        let th = &self.cfg.general.theme;
        // Texte accentué : l'encre garantie à 4,5:1 (HIG FON-05).
        let (fg, accent) = (color(th.fg, 1.0), self.ink().accent);
        let dim = self.ink().dim;
        let head = column![
            text("hyprdesk")
                .font(self.title_font())
                .size(crate::ui::tokens::ts(26.0))
                .color(fg),
            text(format!(
                "{} {}",
                crate::i18n::tr("Version"),
                env!("CARGO_PKG_VERSION")
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(13.0))
            .color(accent),
            text(crate::i18n::tr(env!("CARGO_PKG_DESCRIPTION")))
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(dim),
            text(crate::tr!(
                "Licence {l} · {repo}",
                l = env!("CARGO_PKG_LICENSE").to_string(),
                repo = REPOSITORY.to_string()
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        ]
        .spacing(6);
        let details: Element<'_, UiMsg> = match &p.about.facts {
            None => text("Lecture des informations…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(dim)
                .into(),
            Some(f) => {
                let lines = self.about_text(f);
                container(lines.lines().skip(1).fold(column![].spacing(6), |c, l| {
                    let (k, v) = l.split_once(" : ").unwrap_or((l, ""));
                    c.push(
                        row![
                            text(k.to_string())
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .color(dim)
                                .width(150),
                            text(v.to_string())
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .color(fg),
                        ]
                        .spacing(10),
                    )
                }))
                .padding(12)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    border: iced::Border::default()
                        .rounded(10)
                        .width(1)
                        .color(Color { a: 0.18, ..fg }),
                    ..Default::default()
                })
                .into()
            }
        };
        column![
            head,
            self.section("Ce bureau"),
            details,
            row![
                self.focusable_when(button(
                    text(if p.about.copied {
                        crate::i18n::tr("Copié ✓")
                    } else {
                        crate::i18n::tr("Copier les informations")
                    })
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                )
                .padding([6, 14])
                .on_press_maybe(p.about.facts.is_some().then(|| wrap(Msg::Copy))), (p.about.facts.is_some().then(|| wrap(Msg::Copy))).is_some()),
                self.focusable(button(text("Ouvrir le dépôt").font(self.font).size(crate::ui::tokens::ts(13.0)))
                    .padding([6, 14])
                    .style(button::secondary)
                    .on_press(wrap(Msg::OpenRepo))),
                Space::new().width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            // kinesis_desktop est toujours le bureau complet.
            (!crate::compositeur::kinesis()).then(|| text("Le mode d'installation (installation complète, ou dans la session courante) se change en relançant ./scripts/install.sh --mode full|session depuis le dépôt du bureau.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)),
            text("Pour un rapport de bogue : copiez ces informations, et joignez « hyprdesk doctor ».")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            self.section("Mises à jour de hyprdesk"),
            self.about_updates(p),
            self.section("Fichiers de configuration"),
            text(if p.about.facts.as_ref().is_some_and(|f| f.base) {
                "Vos réglages sont dans kinesis.db, avec ceux de Kinesis, qui les vérifie et garde chaque changement. Votre Lua y est aussi : « kinesis_desktop config lua export » le rend en fichiers, « config lua import » le reprend."
            } else {
                "Dans ~/.config/hypr : les fichiers générés par hyprdesk sont réécrits par les Réglages (ne pas les éditer) ; hyprland.lua et les autres restent à vous. Chaque changement est gardé 30 jours dans l'historique."
            })
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            self.about_files(p),
            row![
                self.focusable(button(text("Ouvrir le dossier").font(self.font).size(crate::ui::tokens::ts(13.0)))
                    .padding([6, 14])
                    .style(button::secondary)
                    .on_press(wrap(Msg::OpenConfigDir))),
                self.focusable(button(text("Historique…").font(self.font).size(crate::ui::tokens::ts(13.0)))
                    .padding([6, 14])
                    .style(button::secondary)
                    .on_press(wrap(Msg::History))),
            ]
            .spacing(10),
            self.section("Nouveautés"),
            self.about_news(),
            self.section("Configuration par défaut"),
            text("Remet chaque composant à sa configuration par défaut : les réglages faits ici (bureau de départ), les fichiers de Hyprland que tient hyprdesk (raccourcis réactivés, clavier et souris aux valeurs de Hyprland en gardant la disposition, écrans en mode préféré, démarrage vide), l'état mémorisé (positions des icônes, places des fenêtres, lancements, notifications). Vos thèmes et widgets perso sont mis de côté. hyprdesk.lua n'est pas touché. Une copie est gardée dans ~/.config/hypr/hyprdesk/sauvegardes. Chaque page a aussi son bouton « Par défaut… ».")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            if p.about.confirm_reset {
                Element::from(
                    row![
                        self.focusable(button(text("Confirmer : tout remettre par défaut").font(self.font).size(crate::ui::tokens::ts(13.0)))
                            .padding([6, 14])
                            .style(button::danger)
                            .on_press(wrap(Msg::Reset))),
                        self.focusable(button(text("Annuler").font(self.font).size(crate::ui::tokens::ts(13.0)))
                            .padding([6, 14])
                            .style(button::secondary)
                            .on_press(wrap(Msg::ResetCancel))),
                    ]
                    .spacing(10),
                )
            } else {
                self.focusable(button(text("Revenir à la configuration par défaut…").font(self.font).size(crate::ui::tokens::ts(13.0)))
                    .padding([6, 14])
                    .style(button::secondary)
                    .on_press(wrap(Msg::Reset)))
            },
            match &p.about.reset {
                Some(Ok(m)) => Element::from(text(m.clone()).font(self.font).size(crate::ui::tokens::ts(12.0)).color(accent)),
                Some(Err(e)) => text(e.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(crate::ui::tone::warning())
                    .into(),
                None => Space::new().into(),
            },
        ]
        .spacing(14)
        .into()
    }

    /// Mise à jour de hyprdesk depuis son dépôt cloné (MLG-506).
    fn about_updates(&self, p: &super::super::panel::Panel) -> Element<'_, UiMsg> {
        use crate::self_update::Mode;
        let dim = self.ink().dim;
        let accent = self.ink().accent;
        let small = |s: String, c: Color| -> Element<'_, UiMsg> {
            text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(c)
                .into()
        };
        let mut col = column![].spacing(10);
        let Some(st) = &p.about.update else {
            return col
                .push(small(crate::i18n::tr("Lecture…").to_string(), dim))
                .into();
        };
        let Some(dir) = &st.dir else {
            // kinesis_desktop ne vient que de son paquet (MLG-793).
            let texte = if hyprdesk_compositeur::bureau::paquet_kinesis() {
                crate::i18n::tr(
                    "hyprdesk n'est pas installé depuis un dépôt cloné : ses mises à jour passent par celles du système.",
                )
            } else {
                crate::i18n::tr(
                    "hyprdesk n'est pas installé depuis un dépôt cloné : ses mises à jour passent par celles du système. Après un git clone, ./scripts/install.sh active ce relevé.",
                )
            };
            return col.push(small(texte.to_string(), dim)).into();
        };
        let s = &st.state;
        let available = s.available();
        let line = if let Some(v) = available {
            Element::from(
                text(crate::tr!(
                    "Version {v} disponible (installée : {i})",
                    v = v,
                    i = crate::self_update::installed()
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(accent),
            )
        } else if let Some(latest) = &s.latest {
            let when = chrono::DateTime::from_timestamp(s.checked as i64, 0)
                .map(|d| {
                    d.with_timezone(&chrono::Local)
                        .format("%d/%m %H:%M")
                        .to_string()
                })
                .unwrap_or_default();
            small(
                crate::tr!(
                    "À jour : dernière release {v}, relevée le {when}",
                    v = latest.as_str(),
                    when = when
                ),
                dim,
            )
        } else {
            small(crate::i18n::tr("Pas encore relevé.").to_string(), dim)
        };
        col = col.push(line);
        if let Some(e) = s.error.as_ref().or(p.about.update_error.as_ref()) {
            col = col.push(small(
                crate::tr!("Dernier essai impossible : {e}", e = e.as_str()),
                crate::ui::tone::warning(),
            ));
        }
        col = col.push(small(crate::tr!("Dépôt : {d}", d = tilde(dir)), dim));
        let btn = |label: &str| {
            button(
                text(crate::i18n::tr(label).to_string())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
            )
            .padding([6, 14])
        };
        let mut buttons = row![].spacing(10).align_y(Alignment::Center);
        if available.is_some() {
            buttons =
                buttons.push(self.focusable(btn("Mettre à jour…").on_press(wrap(Msg::UpdateRun))));
            if s.url.is_some() {
                buttons = buttons.push(
                    self.focusable(
                        btn("Nouveautés")
                            .style(button::secondary)
                            .on_press(wrap(Msg::UpdateNotes)),
                    ),
                );
            }
        }
        let checking = p.about.checking;
        buttons = buttons.push(
            self.focusable_when(
                btn(if checking {
                    "Vérification…"
                } else {
                    "Vérifier maintenant"
                })
                .style(button::secondary)
                .on_press_maybe((!checking).then(|| wrap(Msg::UpdateCheck))),
                !checking,
            ),
        );
        col = col.push(buttons);
        let mode = self.cfg.general.self_update;
        let choice = |m: Mode| {
            self.focusable(
                radio(crate::i18n::tr(mode_label(m)), m, Some(mode), |v| {
                    wrap(Msg::UpdateMode(v))
                })
                .font(self.font),
            )
        };
        col = col.push(self.field("", "self_update", column(Mode::ALL.map(choice)).spacing(6)));
        col = col.push(small(crate::i18n::tr(mode_detail(mode)).to_string(), dim));
        if mode == Mode::Install && !crate::self_update::can_verify() {
            col = col.push(small(
                crate::i18n::tr(crate::self_update::NO_VERIFIER).to_string(),
                crate::ui::tone::warning(),
            ));
        }
        if mode != Mode::Off {
            let (list, cur) = intervals(self.cfg.general.self_update_hours);
            col = col.push(
                self.field(
                    "Fréquence du relevé",
                    "self_update_hours",
                    self.choosable(
                        pick_list(list, Some(cur), |e| wrap(Msg::UpdateHours(e)))
                            .font(self.font)
                            .width(Length::Fixed(200.0)),
                    ),
                ),
            );
        }
        col.into()
    }

    /// Fichiers Lua de ~/.config/hypr, généré par hyprdesk ou à vous.
    fn about_files(&self, p: &super::super::panel::Panel) -> Element<'_, UiMsg> {
        let fg = color(self.cfg.general.theme.fg, 1.0);
        let dim = self.ink().dim;
        let accent = self.ink().accent;
        let Some(f) = &p.about.facts else {
            return Space::new().into();
        };
        let col = f
            .files
            .iter()
            .fold(column![].spacing(4), |c, (name, generated)| {
                c.push(
                    row![
                        text(name.clone())
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg)
                            .width(170),
                        text(if *generated {
                            crate::i18n::tr("généré par hyprdesk")
                        } else {
                            crate::i18n::tr("à vous")
                        })
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(if *generated { accent } else { dim }),
                    ]
                    .spacing(10),
                )
            });
        container(col)
            .padding(12)
            .width(Length::Fill)
            .style(move |_| container::Style {
                border: iced::Border::default()
                    .rounded(10)
                    .width(1)
                    .color(Color { a: 0.18, ..fg }),
                ..Default::default()
            })
            .into()
    }

    /// Ce qu'apporte cette version (en bref ; le détail : CHANGELOG.md).
    fn about_news(&self) -> Element<'_, UiMsg> {
        const NEWS: &[&str] = &[
            "Réglages de Hyprland écrits dans des fichiers générés (appearance.lua, animations.lua, layouts.lua, rules.lua, env.lua, system.lua), et hyprland.lua repris : il ne dit plus autre chose que ce qui tourne.",
            "Historique de la configuration sur 30 jours, avec retour arrière (Général → Historique).",
            "Fenêtres : espacement, bordures (aux couleurs du thème si vous voulez), règles par application, groupes à onglets.",
            "Clavier et souris : curseur, gestes ; Animations : vos courbes, dessinées et éditables.",
            "Écrans : glisser-déposer sur le plan avec aimant, réglage au pixel, repères d'alignement avec Identifier.",
            "Performance : moteur de rendu matériel ou logiciel, carte graphique, fils ; moins de processus et de réveils au repos.",
            "Réglages réorganisés par sujet ; les réglages avancés sont marqués en cyan.",
        ];
        let dim = self.ink().dim;
        NEWS.iter()
            .fold(column![].spacing(6), |c, n| {
                c.push(
                    row![
                        text("•")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(dim),
                        text(crate::i18n::tr(n))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0)),
                    ]
                    .spacing(8),
                )
            })
            .into()
    }

    pub(in crate::ui) fn about_update(&mut self, msg: Msg) -> Task<UiMsg> {
        match msg {
            Msg::OpenConfigDir => {
                let dir = self
                    .config_path
                    .parent()
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_default();
                let _ = crate::launch::open_path(&dir);
                Task::none()
            }
            Msg::History => self.panel_update(super::super::panel::PanelMsg::Tab("history")),
            Msg::Facts(f) => {
                if let Some(p) = self.panel.as_mut() {
                    p.about.facts = Some(f);
                    p.about.copied = false;
                }
                Task::none()
            }
            Msg::Copy => {
                let Some(f) = self.panel.as_ref().and_then(|p| p.about.facts.clone()) else {
                    return Task::none();
                };
                let t = self.about_text(&f);
                Task::perform(
                    async move {
                        let _ = tokio::task::spawn_blocking(move || {
                            use std::io::Write as _;
                            let mut c = std::process::Command::new("wl-copy")
                                .stdin(std::process::Stdio::piped())
                                .spawn()?;
                            if let Some(mut i) = c.stdin.take() {
                                i.write_all(t.as_bytes())?;
                            }
                            c.wait()
                        })
                        .await;
                    },
                    |_| wrap(Msg::Copied),
                )
            }
            Msg::Copied => {
                if let Some(p) = self.panel.as_mut() {
                    p.about.copied = true;
                }
                Task::none()
            }
            Msg::Reset => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                if !p.about.confirm_reset {
                    p.about.confirm_reset = true;
                    p.about.reset = None;
                    return Task::none();
                }
                p.about.confirm_reset = false;
                Task::perform(
                    crate::ui::panel::defaults_job(self.config_path.clone(), None),
                    |r| wrap(Msg::ResetDone(r)),
                )
            }
            Msg::ResetCancel => {
                if let Some(p) = self.panel.as_mut() {
                    p.about.confirm_reset = false;
                }
                Task::none()
            }
            Msg::ResetDone(r) => {
                let ok = r.is_ok();
                if let Some(p) = self.panel.as_mut() {
                    p.about.reset = Some(r);
                }
                // État et configuration relus : l'interface repart des défauts.
                if ok {
                    self.after_defaults("all")
                } else {
                    Task::done(UiMsg::ConfigChanged)
                }
            }
            Msg::UpdateStatus(s) => {
                if let Some(p) = self.panel.as_mut() {
                    p.about.update = Some(s);
                    p.about.checking = false;
                }
                Task::none()
            }
            Msg::UpdateCheck => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.about.checking = true;
                p.about.update_error = None;
                Task::perform(crate::self_update::check_now(), |s| {
                    wrap(Msg::UpdateStatus(s))
                })
            }
            Msg::UpdateRun => {
                let status = self.panel.as_ref().and_then(|p| p.about.update.as_ref());
                let version = status.and_then(|s| s.state.available().map(String::from));
                let Some(dir) = status.and_then(|s| s.dir.clone()) else {
                    return Task::none();
                };
                let terminal = self
                    .cfg
                    .general
                    .apps
                    .get("terminal")
                    .cloned()
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| self.cfg.general.terminal.clone());
                let r = crate::self_update::run_update(&dir, version.as_deref(), &terminal);
                if let Some(p) = self.panel.as_mut() {
                    p.about.update_error = r.err();
                }
                Task::none()
            }
            Msg::UpdateNotes => {
                if let Some(url) = self
                    .panel
                    .as_ref()
                    .and_then(|p| p.about.update.as_ref())
                    .and_then(|s| s.state.url.clone())
                {
                    let _ = std::process::Command::new("xdg-open")
                        .arg(url)
                        .stdin(std::process::Stdio::null())
                        .spawn();
                }
                Task::none()
            }
            Msg::UpdateMode(m) => {
                self.settings.self_update = Some(m);
                self.commit()
            }
            Msg::UpdateHours(e) => {
                self.settings.self_update_hours = Some(e.0);
                self.commit()
            }
            Msg::OpenRepo => {
                let _ = std::process::Command::new("xdg-open")
                    .arg(REPOSITORY)
                    .stdin(std::process::Stdio::null())
                    .spawn();
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_de_chaque_compositeur() {
        let v = |t: &str| version_du_compositeur(&serde_json::from_str(t).unwrap());
        assert_eq!(
            v(r#"{"branch":"main","commit":"abcdef0123","tag":"v0.57.2"}"#).as_deref(),
            Some("v0.57.2 (abcdef0)")
        );
        assert_eq!(
            v(r#"{"branch":"kinesis","commit":"","tag":"v0.57.2","commit_message":"Kinesis 0.1.0"}"#)
                .as_deref(),
            Some("0.1.0")
        );
        assert_eq!(v("{}"), None);
    }
}
