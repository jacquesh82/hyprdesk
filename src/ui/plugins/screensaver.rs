//! Économiseur d'écran : aperçu des scènes HyprScene, intégrées ou
//! installées par l'utilisateur dans `~/.local/share/hyprdesk/scenes`
//! (MLG-489). Le format et le dossier sont tenus par `crate::hyprscene`.
//!
//! Déclenchement (MLG-490) : la scène active et le délai d'inactivité
//! (`idle_screensaver_scene`, `idle_screensaver`) ; hyprdesk les porte dans
//! la configuration de hypridle qu'il écrit (`crate::idle`), avant le
//! verrouillage.
use crate::hyprscene::{self, Installed, Kind};
use crate::i18n::text;
use iced::widget::{Space, button, column, pick_list, row};
use iced::{Alignment, Element, Length, Task};
use std::path::PathBuf;

use super::super::panel::{PanelMsg, SliderLook, SliderSpec};
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "screensaver",
    label: "Économiseur d'écran",
    icon: "hyprdesk-screensaver",
    summary: "Scènes animées HyprDream, HyprFlow et scènes .hyprscene installées.",
    builtin: true,
};

const BIN: &str = "hyprdesk-screensaver";

/// État vide, quand le volet s'affiche hors du tiroir.
static EMPTY: State = State {
    loaded: false,
    scenes: Vec::new(),
    confirm: None,
    report: None,
};

/// Scènes de l'utilisateur, relues à chaque arrivée sur le volet.
#[derive(Debug, Default)]
pub struct State {
    pub loaded: bool,
    pub scenes: Vec<Installed>,
    /// Paquet dont le retrait attend sa confirmation.
    pub confirm: Option<PathBuf>,
    /// Compte rendu du dernier geste (ajout, retrait).
    pub report: Option<Result<String, String>>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Aperçu d'une scène : identifiant intégré ou chemin d'un paquet.
    Preview(String, bool),
    Stop,
    Loaded(Vec<Installed>),
    Add,
    Picked(Option<PathBuf>),
    AskRemove(PathBuf),
    Remove(PathBuf),
    CancelRemove,
    OpenDir,
    /// Scène active (identifiant).
    Scene(String),
    /// Délai en minutes pendant le glissé, puis enregistrement.
    Delay(u32),
    DelayCommit,
}

/// Une scène proposée comme scène active : intégrée ou installée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

/// Les scènes intégrées, puis celles installées et valides (un identifiant
/// une seule fois).
fn choices(installed: &[Installed]) -> Vec<Choice> {
    let mut out: Vec<Choice> = hyprscene::BUILTIN
        .iter()
        .filter_map(|id| hyprscene::Scene::builtin(id))
        .map(|s| Choice {
            id: s.id,
            name: s.name,
        })
        .collect();
    for scene in installed.iter().filter_map(|i| i.scene.as_ref().ok()) {
        if !out.iter().any(|c| c.id == scene.id) {
            out.push(Choice {
                id: scene.id.clone(),
                name: scene.name.clone(),
            });
        }
    }
    out
}

fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Screensaver(m)))
}

/// Relit le dossier des scènes de l'utilisateur.
pub fn load() -> Task<UiMsg> {
    Task::perform(
        async {
            hyprscene::user_dir()
                .map(|d| hyprscene::list(&d))
                .unwrap_or_default()
        },
        |v| wrap(Msg::Loaded(v)),
    )
}

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Dream => "Moteur HyprDream",
        Kind::Flow => "Moteur HyprFlow",
    }
}

impl App {
    fn saver_button<'a>(&self, label: &str, msg: Option<Msg>) -> Element<'a, UiMsg> {
        let on = msg.is_some();
        self.focusable_when(
            button(
                iced::widget::text(crate::i18n::tr(label).to_string())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
            )
            .padding([5, 12])
            .style(button::secondary)
            .on_press_maybe(msg.map(wrap)),
            on,
        )
    }

    /// Une scène installée : nom, moteur, aperçu et retrait (confirmé).
    fn saver_row<'a>(
        &self,
        s: &'a State,
        found: &'a Installed,
        available: bool,
    ) -> Element<'a, UiMsg> {
        let dim = self.ink().dim;
        let small = crate::ui::tokens::ts(12.0);
        let file = found
            .path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let scene = match &found.scene {
            Ok(scene) => scene,
            Err(e) => {
                let warn = crate::ui::tone::warning();
                return row![
                    column![
                        text(file).font(self.font).size(crate::ui::tokens::ts(13.0)),
                        text(crate::tr!("Paquet refusé : {p0}", p0 = e))
                            .font(self.font)
                            .size(small)
                            .color(warn),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    self.saver_actions(s, found, None),
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .into();
            }
        };
        let target = found.path.to_string_lossy().into_owned();
        let preview = available.then_some(Msg::Preview(target, false));
        row![
            column![
                text(scene.name.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
                text(format!(
                    "{} · {}",
                    crate::i18n::tr(kind_label(scene.kind)),
                    file
                ))
                .font(self.font)
                .size(small)
                .color(dim),
            ]
            .spacing(2)
            .width(Length::Fill),
            self.saver_actions(s, found, preview),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
    }

    fn saver_actions<'a>(
        &self,
        s: &State,
        found: &Installed,
        preview: Option<Msg>,
    ) -> Element<'a, UiMsg> {
        if s.confirm.as_ref() == Some(&found.path) {
            return row![
                self.saver_button("Retirer", Some(Msg::Remove(found.path.clone()))),
                self.saver_button("Annuler", Some(Msg::CancelRemove)),
            ]
            .spacing(8)
            .into();
        }
        let mut r = row![].spacing(8);
        if found.scene.is_ok() {
            r = r.push(self.saver_button("Aperçu", preview));
        }
        r.push(self.saver_button("Retirer…", Some(Msg::AskRemove(found.path.clone()))))
            .into()
    }

    pub(in crate::ui) fn screensaver_page(&self) -> Element<'_, UiMsg> {
        let available = crate::companion::path(BIN).is_some();
        let dim = self.ink().dim;
        let small = crate::ui::tokens::ts(12.0);
        let preview = |id: &str, reduced| available.then(|| Msg::Preview(id.to_string(), reduced));
        let status = if available {
            "Moteur HyprScene disponible."
        } else {
            "Le binaire hyprdesk-screensaver doit être installé à côté de hyprdesk."
        };

        let builtin = column![
            text(status).font(self.font).size(small).color(dim),
            row![
                column![
                    text("HyprDream")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0)),
                    text("Une ville vivante, la pluie et un personnage aux cheveux turquoise.")
                        .font(self.font)
                        .size(small)
                        .color(dim),
                ]
                .spacing(2)
                .width(Length::Fill),
                self.saver_button("Aperçu", preview("hyprdream", false)),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            row![
                column![
                    text("HyprFlow")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0)),
                    text("Rubans et particules lumineuses aux mouvements lents.")
                        .font(self.font)
                        .size(small)
                        .color(dim),
                ]
                .spacing(2)
                .width(Length::Fill),
                self.saver_button("Aperçu", preview("hyprflow", false)),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ]
        .spacing(10);

        let s = self
            .panel
            .as_ref()
            .map(|p| &p.screensaver)
            .unwrap_or(&EMPTY);
        let mut mine = column![].spacing(10);
        if !s.loaded {
            mine = mine.push(text("Lecture…").font(self.font).size(small).color(dim));
        } else if s.scenes.is_empty() {
            mine = mine.push(
                text(
                    "Aucune scène installée. Ajoutez un paquet .hyprscene, ou créez-en un avec \
                     hyprdesk-screensaver pack.",
                )
                .font(self.font)
                .size(small)
                .color(dim),
            );
        }
        for found in &s.scenes {
            mine = mine.push(self.saver_row(s, found, available));
        }
        mine = mine.push(
            row![
                self.saver_button("Ajouter une scène…", Some(Msg::Add)),
                self.saver_button("Ouvrir le dossier", Some(Msg::OpenDir)),
                Space::new().width(Length::Fill),
            ]
            .spacing(8),
        );
        if let Some(dir) = hyprscene::user_dir() {
            mine = mine.push(
                text(dir.display().to_string())
                    .font(self.font)
                    .size(small)
                    .color(dim),
            );
        }
        match &s.report {
            Some(Ok(m)) => mine = mine.push(text(m.clone()).font(self.font).size(small)),
            Some(Err(e)) => {
                mine = mine.push(
                    text(e.clone())
                        .font(self.font)
                        .size(small)
                        .color(crate::ui::tone::warning()),
                )
            }
            None => {}
        }

        column![
            self.section("Déclenchement"),
            self.saver_trigger(s, available),
            self.section("Scènes intégrées"),
            builtin,
            self.section("Mes scènes"),
            mine,
            self.section("Aperçu"),
            row![
                self.saver_button("Mouvement réduit", preview("hyprdream", true)),
                self.saver_button("Arrêter", available.then_some(Msg::Stop)),
            ]
            .spacing(8),
            text("L'aperçu se ferme à la reprise de l'activité. Il ne verrouille pas la session.")
                .font(self.font)
                .size(small)
                .color(dim),
        ]
        .spacing(14)
        .into()
    }

    /// Scène active et délai : ce que hypridle lance, et quand (MLG-490).
    fn saver_trigger<'a>(&'a self, s: &'a State, available: bool) -> Element<'a, UiMsg> {
        let i = &self.cfg.general.idle;
        let dim = self.ink().dim;
        let warn = crate::ui::tone::warning();
        let small = crate::ui::tokens::ts(12.0);
        let options = choices(&s.scenes);
        let current = options
            .iter()
            .find(|c| c.id == i.screensaver_scene)
            .cloned();
        let mut col = column![
            self.field(
                "Scène active",
                "idle_screensaver_scene",
                self.choosable(
                    pick_list(options.clone(), current.clone(), |c: Choice| wrap(
                        Msg::Scene(c.id)
                    ))
                    .font(self.font)
                    .text_size(13),
                ),
            ),
            self.field(
                "Démarrer après",
                "idle_screensaver",
                self.slider(
                    &SliderSpec::new(
                        "idle_screensaver",
                        (0.0, 120.0),
                        1.0,
                        |v| wrap(Msg::Delay(v.round() as u32)),
                        wrap(Msg::DelayCommit),
                    ),
                    f64::from(i.screensaver.div_ceil(60)),
                    super::lock::en_minutes,
                    SliderLook::fixed(13.0, 260, Alignment::Start),
                ),
            ),
        ]
        .spacing(14);
        let lock = if i.lock == 0 {
            crate::i18n::tr("La session ne se verrouille jamais sur inactivité.").to_string()
        } else {
            crate::tr!(
                "Verrouillage après {l} min d'inactivité (Verrouillage → Veille) : l'économiseur démarre avant, et s'arrête au verrouillage.",
                l = i.lock.div_ceil(60)
            )
        };
        col = col.push(text(lock).font(self.font).size(small).color(dim));
        let mut alerts: Vec<String> = Vec::new();
        if i.screensaver > 0 {
            if !i.manage {
                alerts.push(crate::i18n::tr("hyprdesk ne gère pas la veille (Verrouillage → Veille) : l'économiseur ne démarrera pas tout seul.").to_string());
            }
            if crate::idle::screensaver_late(i) {
                alerts.push(crate::tr!(
                    "Le verrouillage arrive après {l} min, avant l'économiseur : il ne démarrera pas. Choisissez un délai plus court.",
                    l = i.lock.div_ceil(60)
                ));
            }
            if !available {
                alerts.push(
                    crate::i18n::tr(
                        "Le binaire hyprdesk-screensaver doit être installé à côté de hyprdesk.",
                    )
                    .to_string(),
                );
            }
            if s.loaded && current.is_none() {
                alerts.push(crate::tr!(
                    "La scène « {id} » n'est plus installée : l'économiseur ne démarrera pas.",
                    id = i.screensaver_scene
                ));
            }
        }
        for a in alerts {
            col = col.push(text(a).font(self.font).size(small).color(warn));
        }
        col.into()
    }

    pub(in crate::ui) fn screensaver_update(&mut self, msg: Msg) -> Task<UiMsg> {
        // Réglages de la veille : enregistrés comme ceux de Verrouillage →
        // Veille (hypridle réécrit et relancé au changement).
        match msg {
            Msg::Scene(id) => {
                self.settings.idle_screensaver_scene = Some(id);
                return self.commit();
            }
            Msg::Delay(minutes) => {
                self.settings.idle_screensaver = Some(minutes * 60);
                return self.apply();
            }
            Msg::DelayCommit => return self.commit(),
            _ => {}
        }
        let Some(p) = self.panel.as_mut() else {
            return Task::none();
        };
        let s = &mut p.screensaver;
        match msg {
            Msg::Loaded(v) => {
                s.scenes = v;
                s.loaded = true;
                Task::none()
            }
            Msg::Add => {
                let title = crate::i18n::tr("Ajouter une scène").to_string();
                let filter = crate::i18n::tr("Scènes HyprScene").to_string();
                let start = std::env::var_os("HOME").map(PathBuf::from);
                Task::perform(
                    crate::portal::pick_file(title, start, filter, format!("*.{}", hyprscene::EXT)),
                    |p| wrap(Msg::Picked(p)),
                )
            }
            Msg::Picked(None) => Task::none(),
            Msg::Picked(Some(src)) => {
                s.report = Some(match hyprscene::user_dir() {
                    None => {
                        Err(crate::i18n::tr("Dossier des données introuvable (HOME).").to_string())
                    }
                    Some(dir) => match hyprscene::install(&src, &dir) {
                        Ok((scene, _)) => {
                            Ok(crate::tr!("Scène « {p0} » installée.", p0 = scene.name))
                        }
                        Err(e) => Err(crate::tr!("Paquet refusé : {p0}", p0 = e)),
                    },
                });
                load()
            }
            Msg::AskRemove(path) => {
                s.confirm = Some(path);
                Task::none()
            }
            Msg::CancelRemove => {
                s.confirm = None;
                Task::none()
            }
            Msg::Remove(path) => {
                s.confirm = None;
                let name = path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default();
                s.report = Some(match hyprscene::user_dir() {
                    None => {
                        Err(crate::i18n::tr("Dossier des données introuvable (HOME).").to_string())
                    }
                    Some(dir) => match hyprscene::remove(&path, &dir) {
                        Ok(()) => Ok(crate::tr!("« {p0} » retiré.", p0 = name)),
                        Err(e) => Err(crate::tr!("Retrait impossible : {p0}", p0 = e)),
                    },
                });
                load()
            }
            Msg::OpenDir => {
                if let Some(dir) = hyprscene::user_dir() {
                    let r = std::fs::create_dir_all(&dir)
                        .map_err(|e| e.to_string())
                        .and_then(|()| crate::launch::open_path(&dir));
                    if let Err(e) = r {
                        s.report = Some(Err(e));
                    }
                }
                Task::none()
            }
            Msg::Preview(scene, reduced) => {
                let mut args = vec!["run".to_string(), scene];
                if reduced {
                    args.push("--reduced-motion".into());
                }
                spawn(&args)
            }
            Msg::Stop => spawn(&["stop".to_string()]),
            // Traités plus haut, sans le volet.
            Msg::Scene(_) | Msg::Delay(_) | Msg::DelayCommit => Task::none(),
        }
    }
}

/// Lance le binaire posé à côté de hyprdesk, sans bloquer l'interface.
fn spawn(args: &[String]) -> Task<UiMsg> {
    let Some(bin) = crate::companion::path(BIN) else {
        return Task::none();
    };
    let mut cmd = std::process::Command::new(bin);
    cmd.args(args).stdin(std::process::Stdio::null());
    // Récolter le processus après sa fermeture sans bloquer l'interface.
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => tracing::warn!("HyprScene: {e}"),
    }
    Task::none()
}
