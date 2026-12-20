//! Paquet intégré « Verrouillage » : réglages de `hyprdesk lock` (fond,
//! assombrissement, contenus affichés), empreintes digitales (liste,
//! enregistrement, suppression : `crate::lock::enroll`) et verrouillage
//! immédiat. Domaine : `crate::lock`.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use crate::i18n::text;
use iced::widget::{button, column, pick_list, progress_bar, row};
use iced::{Alignment, Color, Element, Task};

use crate::lock::enroll::{self, Progress, Reader};

use super::super::panel::{PanelMsg, SliderLook, SliderSpec};
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "lock",
    label: "Verrouillage",
    icon: "system-lock-screen",
    summary: "Écran de verrouillage : fond, contenus affichés, verrouiller maintenant.",
    builtin: true,
};

/// Onglets du paquet.
pub const TABS: &[super::SubTab] = &[("ecran", "Écran"), ("veille", "Veille")];

/// Étapes de l'inactivité, dans l'ordre où elles arrivent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleStep {
    Dim,
    Lock,
    Dpms,
    Suspend,
}

/// Doigt proposé à l'enregistrement (nom de fprintd, affiché traduit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finger(pub &'static str);

impl std::fmt::Display for Finger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&enroll::finger_label(self.0))
    }
}

/// Enregistrement d'une empreinte en cours.
#[derive(Debug)]
pub struct Enrolling {
    pub finger: &'static str,
    /// Le lecteur attend le doigt (avant : polkit demande le mot de passe).
    pub started: bool,
    /// Passages réussis, sur `total` (0 : inconnu).
    pub done: u32,
    pub total: u32,
    /// Conseil après un passage raté.
    pub hint: Option<String>,
    /// Arrête l'enregistrement ; lâché avec le tiroir, il l'arrête aussi.
    pub cancel: Option<tokio::sync::oneshot::Sender<()>>,
}

/// Empreintes digitales : lecteur, doigts enregistrés, enregistrement en cours.
#[derive(Debug, Default)]
pub struct State {
    pub loaded: bool,
    /// `None` : pas de fprintd ou pas de lecteur.
    pub reader: Option<Reader>,
    pub choice: Option<Finger>,
    pub enrolling: Option<Enrolling>,
    /// Retour inline : (erreur, texte).
    pub note: Option<(bool, String)>,
}

impl State {
    /// Doigts qui restent à enregistrer.
    pub fn free(&self) -> Vec<Finger> {
        let taken = self.reader.as_ref().map(|r| r.fingers.as_slice());
        enroll::FINGERS
            .into_iter()
            .filter(|f| !taken.is_some_and(|t| t.iter().any(|x| x == f)))
            .map(Finger)
            .collect()
    }

    /// Doigt que le bouton enregistrera : celui choisi s'il est encore
    /// libre, sinon le premier libre.
    pub fn target(&self) -> Option<Finger> {
        let free = self.free();
        self.choice
            .filter(|c| free.contains(c))
            .or_else(|| free.first().copied())
    }
}

/// Relit le lecteur et les empreintes de l'utilisateur.
pub fn load() -> Task<UiMsg> {
    Task::perform(
        async { enroll::list(&crate::lock::pam::current_user()).await },
        |r| wrap(Msg::Fingers(r)),
    )
}

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Lock(m)))
}

/// Valeur d'un délai de veille, en minutes ; zéro : jamais.
pub(super) fn en_minutes(v: f64) -> String {
    let n = v.round() as u32;
    if n == 0 {
        crate::i18n::tr("jamais").to_string()
    } else {
        crate::tr!("{n} min", n = n)
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Blur(bool),
    /// Assombrissement pendant le glissé, puis enregistrement.
    Dim(f32),
    DimCommit,
    ShowUser(bool),
    ShowBattery(bool),
    ShowMedia(bool),
    Fingerprint(bool),
    /// Lecteur et empreintes relus.
    Fingers(Option<Reader>),
    FingerChoice(Finger),
    FingerEnroll,
    FingerProgress(Progress),
    FingerCancel,
    FingerDelete(String),
    FingerDeleted(Result<(), String>),
    LockNow,
    /// hyprdesk gère la veille (hypridle).
    IdleManage(bool),
    /// Une lecture vidéo retient la veille (`crate::idle_video`).
    IdleVideo(bool),
    /// Écrans éteints à la main : le volume les rallume.
    WakeVolume(bool),
    /// Délai d'une étape en minutes pendant le glissé (0 = jamais), puis enregistrement.
    IdleDelay(IdleStep, u32),
    IdleCommit,
    /// Capot refermé : situation (batterie, secteur, écran externe) → action.
    Lid(LidCase, crate::config::LidAction),
}

/// Situation du capot refermé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LidCase {
    Battery,
    Ac,
    Docked,
}

impl App {
    pub(in crate::ui) fn lock_page(&self) -> Element<'_, UiMsg> {
        if self.on_subtab(INFO.id, "veille") {
            return self.idle_section();
        }
        let g = &self.cfg.general;
        let l = &g.lock;
        let dim = self.ink().dim;
        // D'où vient le fond du verrouillage : image propre, ou celle du bureau
        // (donc du thème), scène étalée comprise.
        let origin = match &l.image {
            Some(p) => format!(
                "Image propre au verrouillage : {} (hyprdesk config unset lock_image pour \
                 reprendre celle du bureau).",
                p.display()
            ),
            None => {
                let primary = self.primary_monitor().unwrap_or_default();
                let ws = self
                    .monitors
                    .iter()
                    .find(|m| m.name == primary)
                    .map(|m| m.workspace.clone())
                    .unwrap_or_else(|| "1".into());
                let d = crate::config::resolve::resolve(&self.cfg, &primary, &ws);
                match d.wallpaper {
                    Some(w) if w.span_lock => crate::tr!(
                        "Le fond du bureau, thème « {p0} » : la scène étalée sur les écrans, \
                         chacun en montre sa part. Une image propre : hyprdesk config set \
                         lock_image <chemin>.",
                        p0 = g.theme.name
                    ),
                    Some(_) => crate::tr!(
                        "Le fond du bureau de l'écran principal (thème « {p0} »). Une image \
                         propre : hyprdesk config set lock_image <chemin>.",
                        p0 = g.theme.name
                    ),
                    None => crate::i18n::tr(
                        "Aucun fond d'écran : la couleur « fond sans image » du thème. \
                             Une image propre : hyprdesk config set lock_image <chemin>.",
                    )
                    .to_string(),
                }
            }
        };
        column![
            self.section("Fond"),
            self.field(
                "Fond flouté",
                "lock_blur",
                self.focusable(self.toggle(l.blur).on_toggle(|v| wrap(Msg::Blur(v)))),
            ),
            self.field(
                "Assombrissement",
                "lock_dim",
                // En pour cent, comme la valeur affichée : le domaine du
                // réglage (0 à 0,9) est celui du voile.
                self.slider(
                    &SliderSpec::new(
                        "lock_screen_dim",
                        (0.0, 90.0),
                        5.0,
                        |v| wrap(Msg::Dim((v / 100.0) as f32)),
                        wrap(Msg::DimCommit),
                    ),
                    (f64::from(l.dim) * 100.0).round(),
                    |v| format!("{:.0} %", v),
                    SliderLook::fixed(13.0, 260, Alignment::Start),
                ),
            ),
            text(origin).font(self.font).size(crate::ui::tokens::ts(12.0)).color(dim),
            self.section("Contenus"),
            column![
                self.focusable(self.toggle(l.show_user)
                    .label(crate::i18n::tr(
                        "Nom et avatar (AccountsService, sinon ~/.face)"
                    ))
                    .on_toggle(|v| wrap(Msg::ShowUser(v)))),
                self.focusable(self.toggle(l.show_battery)
                    .label(crate::i18n::tr("Batterie"))
                    .on_toggle(|v| wrap(Msg::ShowBattery(v)))),
                self.focusable(self.toggle(l.show_media)
                    .label(crate::i18n::tr("Morceau en cours, lecture / pause"))
                    .on_toggle(|v| wrap(Msg::ShowMedia(v)))),
                self.focusable_when(self.toggle(l.fingerprint && crate::policy::get().fingerprint_allowed())
                    .label(crate::i18n::tr(
                        "Empreinte digitale à la place du mot de passe (fprintd)"
                    ))
                    .on_toggle_maybe(
                        crate::policy::get()
                            .fingerprint_allowed()
                            .then_some(|v| wrap(Msg::Fingerprint(v)))
                    ), (crate::policy::get()
                            .fingerprint_allowed()
                            .then_some(|v| wrap(Msg::Fingerprint(v)))).is_some()),
                text(if !crate::policy::get().fingerprint_allowed() {
                    crate::tr!(
                        "Empreinte interdite par l'administrateur ({p}).",
                        p = crate::policy::PATH
                    )
                } else if crate::doctor::has("fprintd") {
                    crate::tr!(
                        "Activée, une empreinte reconnue suffit à déverrouiller, sans mot de passe. \
                         Vérifiée par le service PAM « {s} », sinon par fprintd puis la phase \
                         account de PAM ; chaque déverrouillage par empreinte est journalisé.",
                        s = crate::lock::pam::fingerprint_service().unwrap_or("hyprdesk-fingerprint")
                    )
                } else {
                    crate::i18n::tr(
                        "fprintd n'est pas installé (paquet fprintd) : sans lui, \
                         l'écran de verrouillage ne demande que le mot de passe.",
                    )
                    .to_string()
                })
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(if crate::doctor::has("fprintd") {
                    dim
                } else {
                    crate::ui::tone::warning()
                }),
            ]
            .spacing(8),
            self.fingerprints_section(),
            self.section("Sécurité"),
            text(crate::tr!(
                "Protocole de verrouillage de Wayland : si l'écran de verrouillage s'arrête, \
                 la session reste verrouillée. Mot de passe vérifié par PAM (service « {p0} », \
                 phase account comprise), délai croissant après trois échecs. \
                 Le contenu dérive lentement et s'estompe au repos, pour ne pas marquer l'écran.",
                p0 = crate::lock::pam::service()
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            self.focusable(button(text("Verrouiller maintenant").font(self.font).size(crate::ui::tokens::ts(13.0)))
                .padding([6, 14])
                .on_press(wrap(Msg::LockNow))),
        ]
        .spacing(14)
        .into()
    }

    /// Empreintes digitales : doigts enregistrés, enregistrement, suppression.
    fn fingerprints_section(&self) -> Element<'_, UiMsg> {
        if !crate::doctor::has("fprintd") || !crate::policy::get().fingerprint_allowed() {
            return column![].into();
        }
        let ink = self.ink();
        let warn = crate::ui::tone::warning();
        let note = |s: String, c: Color| -> Element<'_, UiMsg> {
            text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(c)
                .into()
        };
        let mut col = column![self.section("Empreintes digitales")].spacing(10);
        let Some(s) = self
            .panel
            .as_ref()
            .map(|p| &p.fingerprints)
            .filter(|s| s.loaded)
        else {
            return col
                .push(
                    text("Lecture…")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(ink.dim),
                )
                .into();
        };
        let Some(reader) = &s.reader else {
            return col
                .push(
                    text("Aucun lecteur d'empreintes détecté.")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(ink.dim),
                )
                .into();
        };
        col = col.push(note(crate::tr!("Lecteur : {n}", n = reader.name), ink.dim));
        if reader.fingers.is_empty() {
            col = col.push(note(
                crate::i18n::tr(
                    "Aucune empreinte enregistrée : l'écran de verrouillage ne demande que \
                     le mot de passe.",
                )
                .to_string(),
                warn,
            ));
        } else if !self.cfg.general.lock.fingerprint {
            col = col.push(note(
                crate::i18n::tr(
                    "Pour déverrouiller avec, activez « Empreinte digitale à la place du \
                     mot de passe » ci-dessus.",
                )
                .to_string(),
                warn,
            ));
        }
        let idle = s.enrolling.is_none();
        for f in &reader.fingers {
            col = col.push(
                row![
                    text(enroll::finger_label(f))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .width(200),
                    self.focusable_when(
                        button(
                            text("Supprimer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([4, 10])
                        .on_press_maybe(idle.then(|| wrap(Msg::FingerDelete(f.clone())))),
                        (idle.then(|| wrap(Msg::FingerDelete(f.clone())))).is_some()
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }
        if let Some(e) = &s.enrolling {
            let name = enroll::finger_label(e.finger);
            col = col.push(
                text(if !e.started {
                    crate::tr!(
                        "{f} : donnez votre mot de passe dans la fenêtre d'autorisation…",
                        f = name
                    )
                } else if e.total > 0 {
                    crate::tr!(
                        "{f} : posez le doigt sur le lecteur, levez-le, puis recommencez \
                         ({n} sur {t}).",
                        f = name,
                        n = e.done,
                        t = e.total
                    )
                } else {
                    crate::tr!(
                        "{f} : posez le doigt sur le lecteur, levez-le, puis recommencez.",
                        f = name
                    )
                })
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0)),
            );
            if e.started && e.total > 0 {
                col = col.push(
                    iced::widget::container(progress_bar(
                        0.0..=e.total as f32,
                        e.done.min(e.total) as f32,
                    ))
                    .width(320)
                    .height(8),
                );
            }
            if let Some(h) = &e.hint {
                col = col.push(note(h.clone(), warn));
            }
            col = col.push(
                self.focusable(
                    button(
                        text("Annuler")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0)),
                    )
                    .padding([6, 14])
                    .on_press(wrap(Msg::FingerCancel)),
                ),
            );
        } else if let Some(target) = s.target() {
            col = col.push(
                row![
                    self.choosable(
                        pick_list(s.free(), Some(target), |f| wrap(Msg::FingerChoice(f)))
                            .font(self.font)
                            .text_size(13)
                    ),
                    self.focusable(
                        button(
                            text("Enregistrer ce doigt")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                        )
                        .padding([6, 14])
                        .on_press(wrap(Msg::FingerEnroll))
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }
        if let Some((error, t)) = &s.note {
            col = col.push(note(t.clone(), if *error { warn } else { ink.accent }));
        }
        col.push(note(
            crate::i18n::tr(
                "Enregistrer ou supprimer une empreinte demande votre mot de passe (polkit). \
                 Les empreintes sont gardées par fprintd, pas par hyprdesk.",
            )
            .to_string(),
            ink.dim,
        ))
        .into()
    }

    /// Inactivité et veille : hypridle orchestré par hyprdesk.
    fn idle_section(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let i = &g.idle;
        let dim = self.ink().dim;
        let warn = color(g.theme.accent, 1.0);
        let mut col = column![
            self.section("Veille"),
            text("À chaque étape, après ce délai sans activité. hyprdesk écrit la configuration de hypridle et le lance ; une application qui demande à rester éveillée (vidéo, appel) l'en empêche.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            self.field(
                "Retenir la veille pendant une lecture vidéo",
                "idle_video",
                self.focusable(self.toggle(i.video).on_toggle(|v| wrap(Msg::IdleVideo(v)))),
            ),
            text("Une lecture vidéo (mpv, VLC, SMPlayer, un navigateur…) reporte chaque étape tant qu'elle dure : le film ne s'assombrit pas, ne se verrouille pas, les écrans ne s'éteignent pas, la veille ne part pas. À la fin de la lecture ou à la pause, la veille reprend dans les secondes qui suivent. hypridle tenait déjà les lecteurs qui le demandent d'eux-mêmes (écran de veille D-Bus, portail Inhibit) ; ce réglage ajoute ceux qui ne le demandent pas. Le verrou n'attend pas une vidéo quand l'administrateur impose le verrouillage.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        ]
        .spacing(14);
        if let Some(max) = crate::policy::get().idle_lock_max {
            col = col.push(
                text(crate::tr!(
                    "Imposé par l'administrateur ({p}) : verrouillage au plus tard après {n} min d'inactivité.",
                    p = crate::policy::PATH,
                    n = (max as u64).div_ceil(60)
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(warn),
            );
        }
        if !crate::launch::executable("hypridle") {
            col = col.push(
                text("hypridle est absent (paquet hypridle) : rien ne se passera à l'inactivité.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(warn),
            );
        }
        if let Some(pid) = crate::idle::foreign_cached() {
            let feature = crate::i18n::tr("Veille et verrouillage automatique").to_string();
            col = col.push(
                row![
                    text(crate::tr!(
                        "Un hypridle lancé hors de hyprdesk tourne déjà (pid {pid}). Pour que hyprdesk gère la veille, retirez son lancement de hyprland.lua : deux hypridle verrouilleraient deux fois.",
                        pid = pid
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(if i.manage { warn } else { dim })
                    .width(iced::Length::Fill),
                    self.lyra_button(
                        &feature,
                        crate::takeover::ask_prompt(&feature, &format!("hypridle (pid {pid})")),
                    ),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center),
            );
        }
        if !i.manage {
            return col
                .push(
                    text("hyprdesk ne gère pas la veille : les délais se règlent dans votre configuration de hypridle.")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                )
                .push(self.lid_section())
                .push(self.idle_adv())
                .into();
        }
        for (step, label, key, secs) in [
            (IdleStep::Dim, "Assombrir l'écran", "idle_dim", i.dim),
            (IdleStep::Lock, "Verrouiller", "idle_lock", i.lock),
            (IdleStep::Dpms, "Éteindre les écrans", "idle_dpms", i.dpms),
            (
                IdleStep::Suspend,
                "Mettre en veille",
                "idle_suspend",
                i.suspend,
            ),
        ] {
            let minutes = secs.div_ceil(60);
            col = col.push(self.field(
                label,
                key,
                self.slider(
                    &SliderSpec::new(
                        key,
                        (0.0, 120.0),
                        1.0,
                        move |v| wrap(Msg::IdleDelay(step, v.round() as u32)),
                        wrap(Msg::IdleCommit),
                    ),
                    f64::from(minutes),
                    en_minutes,
                    SliderLook::fixed(13.0, 260, Alignment::Start),
                ),
            ));
        }
        // Économiseur d'écran (MLG-490) : réglé dans son volet, rappelé ici
        // avec les autres délais.
        let saver = if i.screensaver == 0 {
            crate::i18n::tr("Économiseur d'écran : jamais (Réglages → Économiseur d'écran).")
                .to_string()
        } else {
            crate::tr!(
                "Économiseur d'écran après {n} min, scène « {s} » (Réglages → Économiseur d'écran).",
                n = i.screensaver.div_ceil(60),
                s = i.screensaver_scene
            )
        };
        col = col.push(
            text(saver)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        // Écran éteint avant le verrouillage : averti, délais gardés (MLG-140).
        if let Some(w) = crate::idle::exposure(&self.cfg.general.idle) {
            col = col.push(
                text(w)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(crate::ui::tone::warning()),
            );
        }
        col = col.push(
            text("Avant une mise en veille, la session est toujours verrouillée ; au réveil, les écrans se rallument. Assombrir passe par brightnessctl.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        col.push(self.lid_section()).push(self.idle_adv()).into()
    }

    /// Qui tient la veille, et ce qui rallume des écrans éteints à la main :
    /// le repli avancé de l'onglet (MLG-620).
    fn idle_adv(&self) -> Element<'_, UiMsg> {
        let i = &self.cfg.general.idle;
        let dim = self.ink().dim;
        self.adv("Gestion par hyprdesk et réveil par le volume", || column![
            self.field(
                "hyprdesk gère la veille",
                "idle_manage",
                self.focusable(self.toggle(i.manage).on_toggle(|v| wrap(Msg::IdleManage(v)))),
            ),
            // Veille des écrans (Panorama → Système, `hyprdesk screens-off`) :
            // indépendante de hypridle.
            self.field(
                "Veille des écrans : un changement de volume rallume les écrans",
                "idle_wake_volume",
                self.focusable(self.toggle(i.wake_volume).on_toggle(|v| wrap(Msg::WakeVolume(v)))),
            ),
            text("Veille des écrans (Panorama → Système, ou hyprdesk screens-off) : les écrans s'éteignent, la machine reste allumée. La souris et le clavier les rallument selon les réglages de Hyprland (Réveil et verrouillage).")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            self.hyprset_groups("veille"),
        ]
        .spacing(14))
    }

    /// Capot d'un portable : ce que fait sa fermeture (`crate::lid`).
    fn lid_section(&self) -> Element<'_, UiMsg> {
        use crate::config::LidAction;
        let i = &self.cfg.general.idle;
        let dim = self.ink().dim;
        let mut col = column![
            self.section("Capot de l'écran"),
            text("Quand le capot du portable se referme. « Comme le système » laisse logind décider (le plus souvent : mise en veille) ; un autre choix fait tenir le capot par hyprdesk, qui verrouille toujours avant une veille ou une hibernation.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        ]
        .spacing(14);
        if !crate::lid::has_lid() {
            col = col.push(
                text("Aucun capot détecté sur ce poste : ces réglages servent au portable qui partage cette configuration.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        for (case, label, key, cur) in [
            (
                LidCase::Battery,
                "Sur batterie",
                "idle_lid_battery",
                i.lid_battery,
            ),
            (LidCase::Ac, "Sur secteur", "idle_lid_ac", i.lid_ac),
            (
                LidCase::Docked,
                "Avec un écran externe",
                "idle_lid_docked",
                i.lid_docked,
            ),
        ] {
            col = col.push(
                self.field(
                    label,
                    key,
                    self.choosable(
                        pick_list(LidAction::ALL, Some(cur), move |a| wrap(Msg::Lid(case, a)))
                            .font(self.font)
                            .text_size(13),
                    ),
                ),
            );
        }
        col = col.push(
            text("« Éteindre l'écran du portable » : avec un écran externe, l'écran du portable est désactivé et ses workspaces passent sur l'externe ; il revient à l'ouverture. Seul, il s'éteint simplement. Hibernation : il faut une partition d'échange assez grande et le réveil configuré (resume).")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        col.into()
    }

    pub(in crate::ui) fn lock_update(&mut self, msg: Msg) -> Task<UiMsg> {
        match msg {
            Msg::IdleManage(v) => {
                self.settings.idle_manage = Some(v);
                self.commit()
            }
            Msg::IdleVideo(v) => {
                self.settings.idle_video = Some(v);
                self.commit()
            }
            Msg::WakeVolume(v) => {
                self.settings.idle_wake_volume = Some(v);
                self.commit()
            }
            Msg::IdleDelay(step, minutes) => {
                let secs = Some(minutes * 60);
                match step {
                    IdleStep::Dim => self.settings.idle_dim = secs,
                    IdleStep::Lock => self.settings.idle_lock = secs,
                    IdleStep::Dpms => self.settings.idle_dpms = secs,
                    IdleStep::Suspend => self.settings.idle_suspend = secs,
                }
                self.apply()
            }
            Msg::IdleCommit => self.commit(),
            Msg::Lid(case, a) => {
                let v = Some(a);
                match case {
                    LidCase::Battery => self.settings.idle_lid_battery = v,
                    LidCase::Ac => self.settings.idle_lid_ac = v,
                    LidCase::Docked => self.settings.idle_lid_docked = v,
                }
                self.commit()
            }
            Msg::Blur(v) => {
                self.settings.lock_blur = Some(v);
                self.commit()
            }
            Msg::Dim(v) => {
                self.settings.lock_dim = Some(v);
                self.apply()
            }
            Msg::DimCommit => self.commit(),
            Msg::ShowUser(v) => {
                self.settings.lock_show_user = Some(v);
                self.commit()
            }
            Msg::ShowBattery(v) => {
                self.settings.lock_show_battery = Some(v);
                self.commit()
            }
            Msg::ShowMedia(v) => {
                self.settings.lock_show_media = Some(v);
                self.commit()
            }
            Msg::Fingerprint(v) => {
                self.settings.lock_fingerprint = Some(v);
                self.commit()
            }
            Msg::Fingers(r) => {
                if let Some(p) = self.panel.as_mut() {
                    p.fingerprints.reader = r;
                    p.fingerprints.loaded = true;
                }
                Task::none()
            }
            Msg::FingerChoice(f) => {
                if let Some(p) = self.panel.as_mut() {
                    p.fingerprints.choice = Some(f);
                }
                Task::none()
            }
            Msg::FingerEnroll => {
                let Some(s) = self.panel.as_mut().map(|p| &mut p.fingerprints) else {
                    return Task::none();
                };
                let (Some(target), None) = (s.target(), &s.enrolling) else {
                    return Task::none();
                };
                let (tx, rx) = tokio::sync::oneshot::channel();
                s.note = None;
                s.enrolling = Some(Enrolling {
                    finger: target.0,
                    started: false,
                    done: 0,
                    total: 0,
                    hint: None,
                    cancel: Some(tx),
                });
                Task::run(
                    enroll::enroll(crate::lock::pam::current_user(), target.0.to_string(), rx),
                    |p| wrap(Msg::FingerProgress(p)),
                )
            }
            Msg::FingerProgress(p) => {
                let Some(s) = self.panel.as_mut().map(|p| &mut p.fingerprints) else {
                    return Task::none();
                };
                let Some(e) = s.enrolling.as_mut() else {
                    return Task::none();
                };
                match p {
                    Progress::Started(total) => {
                        e.started = true;
                        e.total = total;
                    }
                    Progress::Stage => {
                        e.done += 1;
                        e.hint = None;
                    }
                    Progress::Retry(h) => e.hint = Some(h),
                    Progress::Done => {
                        s.note = Some((
                            false,
                            crate::tr!(
                                "Empreinte enregistrée : {f}.",
                                f = enroll::finger_label(e.finger)
                            ),
                        ));
                        s.enrolling = None;
                        s.choice = None;
                        return load();
                    }
                    Progress::Cancelled => s.enrolling = None,
                    Progress::Failed(m) => {
                        s.note = Some((true, m));
                        s.enrolling = None;
                    }
                }
                Task::none()
            }
            Msg::FingerCancel => {
                if let Some(tx) = self
                    .panel
                    .as_mut()
                    .and_then(|p| p.fingerprints.enrolling.as_mut())
                    .and_then(|e| e.cancel.take())
                {
                    let _ = tx.send(());
                }
                Task::none()
            }
            Msg::FingerDelete(f) => {
                if let Some(p) = self.panel.as_mut() {
                    p.fingerprints.note = None;
                }
                Task::perform(
                    async move { enroll::delete(&crate::lock::pam::current_user(), &f).await },
                    |r| wrap(Msg::FingerDeleted(r)),
                )
            }
            Msg::FingerDeleted(r) => {
                if let (Err(e), Some(p)) = (r, self.panel.as_mut()) {
                    p.fingerprints.note = Some((true, e));
                }
                load()
            }
            Msg::LockNow => {
                let exe = std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "hyprdesk".into());
                let cmd = format!("{} lock", crate::launch::sh_quote(&exe));
                Task::perform(
                    async move {
                        let _ = tokio::task::spawn_blocking(move || crate::hypr::exec(&cmd)).await;
                    },
                    |_| UiMsg::Noop,
                )
            }
        }
    }
}
