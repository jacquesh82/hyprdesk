//! Paquet intégré « Applications » : applications par défaut par rôle
//! (navigateur, terminal, fichiers, éditeur, images, vidéo, audio, PDF, mail,
//! assistant IA). Un choix est enregistré dans `settings.lua` et devient aussi
//! la valeur du système (`xdg-mime`, `xdg-terminals.list`). Domaine : `crate::apps`.
//! La section « Dialogue de fichiers » choisit le dialogue d'ouverture et
//! d'enregistrement de toutes les applications (`crate::filedialog`, MLG-368).
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::collections::{BTreeMap, HashMap};

use crate::i18n::text;
use iced::widget::{button, column, pick_list, row, text_input};
use iced::{Alignment, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::apps::{self, ROLES};
use crate::filedialog::{self, Backend};

pub const INFO: PluginInfo = PluginInfo {
    id: "apps",
    label: "Applications",
    icon: "applications-other",
    summary: "Applications par défaut : navigateur, terminal, images, vidéo, assistant IA…",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Apps(m)))
}

/// État d'écran : valeurs du système, commandes en cours de saisie.
#[derive(Default)]
pub struct State {
    pub system: BTreeMap<String, Option<String>>,
    pub custom: HashMap<String, String>,
    /// État du dialogue de fichiers (portail, implémentations, signets).
    pub dialog: Option<filedialog::Etat>,
    /// Gestionnaire de fichiers relié au bureau (MLG-369).
    pub fm: Option<crate::filemanager::Etat>,
    /// Permissions des applications : qui répond, ce qui est accordé
    /// (MLG-388).
    pub permissions: Option<Permissions>,
}

/// Relevé de la section « Permissions des applications » (MLG-388) : qui sert
/// les dialogues de permission et « Ouvrir avec », et les permissions gardées
/// par le magasin du portail.
#[derive(Debug, Clone)]
pub struct Permissions {
    /// (libellé, implémentation qui répond).
    pub répondants: Vec<(&'static str, Option<String>)>,
    pub liste: Result<Vec<crate::permission_store::Permission>, String>,
}

/// Les interfaces dont la section dit qui répond.
const RÉPONDANTS: [(&str, &str); 2] = [
    (
        "Permissions (caméra, position…)",
        crate::portal_access::ACCESS,
    ),
    (
        "Ouvrir avec (choix d'application)",
        crate::portal_appchooser::APP_CHOOSER,
    ),
];

/// Relevé des permissions, hors du fil de l'interface.
pub fn load_permissions() -> Task<UiMsg> {
    Task::perform(
        async {
            let ifaces: Vec<&'static str> = RÉPONDANTS.iter().map(|(_, i)| *i).collect();
            let noms =
                tokio::task::spawn_blocking(move || crate::fdo_services::qui_répond(&ifaces))
                    .await
                    .unwrap_or_default();
            let répondants = RÉPONDANTS
                .iter()
                .enumerate()
                .map(|(k, (label, _))| (*label, noms.get(k).cloned().flatten()))
                .collect();
            Permissions {
                répondants,
                liste: crate::permission_store::lire().await,
            }
        },
        |p| wrap(Msg::PermissionsLoaded(p)),
    )
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Choix d'une application (ou d'une commande) pour un rôle.
    Pick(String, String),
    Custom(String, String),
    CustomSubmit(String),
    /// Revenir à l'application du système pour ce rôle.
    UseSystem(String),
    SystemLoaded(BTreeMap<String, Option<String>>),
    /// Choix du dialogue de fichiers (`None` : celui de chaque application).
    Dialog(Option<Backend>),
    DialogLoaded(filedialog::Etat),
    /// Arrière-plan des dialogues (`dialog_backdrop`).
    Backdrop(crate::voile::Fond),
    FmLoaded(crate::filemanager::Etat),
    /// Pose « Coup d'œil » dans le menu du gestionnaire choisi.
    FmPose,
    /// Aucun gestionnaire : Thunar s'installe dans un terminal.
    FmInstall,
    PermissionsLoaded(Permissions),
    /// Retire une permission accordée (le magasin du portail).
    Retirer(crate::permission_store::Permission),
}

/// Choix d'une liste : valeur enregistrée, libellé affiché.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    value: String,
    label: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// État du dialogue de fichiers pour `value` (`file_dialog`), relevé hors du
/// fil de l'interface (appels au bus bornés).
pub fn load_dialog(value: String) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                filedialog::etat(&filedialog::Roots::from_env(), filedialog::choice(&value))
            })
            .await
            .unwrap_or_default()
        },
        |e| wrap(Msg::DialogLoaded(e)),
    )
}

/// Relevé du gestionnaire de fichiers (MLG-369), hors du fil de l'interface.
pub fn load_fm(
    cfg: std::sync::Arc<crate::config::Config>,
    apps: std::sync::Arc<Vec<crate::launch::AppInfo>>,
) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || crate::filemanager::etat(&cfg, &apps))
                .await
                .unwrap_or_default()
        },
        |e| wrap(Msg::FmLoaded(e)),
    )
}

/// Choix de la liste du dialogue : implémentation, ou aucune.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogChoice {
    backend: Option<Backend>,
    label: String,
}

impl std::fmt::Display for DialogChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Valeurs du système pour tous les rôles (lancé hors du fil de l'interface).
pub fn load_system() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(|| {
                ROLES
                    .iter()
                    .map(|r| (r.id.to_string(), apps::system_default(r)))
                    .collect::<BTreeMap<_, _>>()
            })
            .await
            .unwrap_or_default()
        },
        |m| wrap(Msg::SystemLoaded(m)),
    )
}

impl App {
    pub(in crate::ui) fn apps_page(&self) -> Element<'_, UiMsg> {
        let Some(p) = &self.panel else {
            return text("").into();
        };
        let dim = self.ink().dim;
        let mut col = column![
            self.section("Applications par défaut"),
            text(
                "Le choix va dans le fichier du bureau hyprdesk \
                 (~/.config/hyprdesk-mimeapps.list) : l'ouverture des fichiers \
                 et « hyprdesk open <rôle> » la lisent d'abord."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        ]
        .spacing(14);
        for r in ROLES {
            let current = self.cfg.general.apps.get(r.id).cloned();
            let mut choices: Vec<Choice> = apps::candidates(r, &self.apps)
                .into_iter()
                .map(|(value, label)| Choice { value, label })
                .collect();
            if r.id == "files" {
                choices.insert(
                    0,
                    Choice {
                        value: "@system".into(),
                        label: crate::i18n::tr("Celle du système").to_string(),
                    },
                );
            }
            // Choix en place hors de la liste : une commande, ou une
            // application désinstallée depuis (signalée, pas proposée ailleurs).
            if let Some(v) = &current
                && !choices.iter().any(|c| &c.value == v)
            {
                choices.insert(
                    0,
                    Choice {
                        value: v.clone(),
                        label: if apps::installed(v, &self.apps) {
                            crate::tr!("{v} (commande)", v = v)
                        } else {
                            crate::tr!("{v} (non installée)", v = v)
                        },
                    },
                );
            }
            let selected = current
                .as_ref()
                .or_else(|| {
                    if r.id == "files" {
                        p.apps.fm.as_ref().and_then(|state| state.id.as_ref())
                    } else {
                        None
                    }
                })
                .and_then(|v| choices.iter().find(|c| &c.value == v).cloned());
            let system = p.apps.system.get(r.id).cloned().flatten();
            let missing = |s: &str| {
                if apps::installed(s, &self.apps) {
                    ""
                } else {
                    crate::i18n::tr(" (non installée)")
                }
            };
            let status = match (&current, &system) {
                (Some(_), Some(s)) => crate::tr!("système : {s}{m}", s = s, m = missing(s)),
                (None, Some(s)) => crate::tr!("celle du système : {s}{m}", s = s, m = missing(s)),
                (_, None) => crate::i18n::tr("aucune au système").into(),
            };
            let role = r.id.to_string();
            let role_custom = role.clone();
            let role_submit = role.clone();
            let mut controls = row![
                self.choosable(
                    pick_list(choices, selected, move |c: Choice| {
                        wrap(Msg::Pick(role.clone(), c.value))
                    })
                    .placeholder(crate::i18n::tr("Celle du système"))
                    .font(self.font)
                    .width(240)
                ),
                text_input(
                    crate::i18n::tr("ou une commande"),
                    p.apps.custom.get(r.id).map(String::as_str).unwrap_or("")
                )
                .font(self.font)
                .on_input(move |v| wrap(Msg::Custom(role_custom.clone(), v)))
                .on_submit(wrap(Msg::CustomSubmit(role_submit)))
                .padding(6)
                .width(170),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if current.is_some() {
                controls = controls.push(
                    self.focusable(
                        button(
                            text(if r.id == "files" {
                                crate::i18n::tr("Par défaut")
                            } else {
                                crate::i18n::tr("Système")
                            })
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 8])
                        .style(button::secondary)
                        .on_press(wrap(Msg::UseSystem(r.id.to_string()))),
                    ),
                );
            }
            col = col.push(
                self.field(
                    r.label,
                    "",
                    column![
                        controls,
                        text(status)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim)
                    ]
                    .spacing(4)
                    .width(Length::Fill),
                ),
            );
        }
        col = col.push(self.file_manager_section());
        col = col.push(self.file_dialog_section());
        col = col.push(self.permissions_section());
        col.into()
    }

    /// Section « Permissions des applications » (MLG-388) : qui répond aux
    /// demandes de permission et à « Ouvrir avec », puis les permissions que
    /// les applications ont reçues par le portail, chacune retirable.
    fn permissions_section(&self) -> Element<'_, UiMsg> {
        use crate::permission_store as ps;
        let dim = self.ink().dim;
        let fg = self.ink().fg;
        let petit = |s: String, c| {
            text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(c)
        };
        let etat = self
            .panel
            .as_ref()
            .and_then(|p| p.apps.permissions.as_ref());
        let mut qui = column![].spacing(2);
        let mut liste = column![].spacing(6);
        match etat {
            Some(e) => {
                for (label, nom) in &e.répondants {
                    let label = crate::i18n::tr(label);
                    let (marque, ligne, c) = match nom.as_deref() {
                        Some(crate::filechooser::PORTAL_ID) => {
                            ("✓", crate::tr!("{l} : hyprdesk", l = label), dim)
                        }
                        Some(n) => (
                            "·",
                            crate::tr!("{l} : {n} (hyprdesk ne répond pas)", l = label, n = n),
                            fg,
                        ),
                        None => ("✗", crate::tr!("{l} : personne", l = label), fg),
                    };
                    qui = qui.push(petit(format!("{marque} {ligne}"), c));
                }
                match &e.liste {
                    Ok(v) if v.is_empty() => {
                        liste = liste.push(petit(
                            crate::i18n::tr(
                                "Aucune application n'a reçu de permission par le portail.",
                            )
                            .to_string(),
                            dim,
                        ));
                    }
                    Ok(v) => {
                        for p in v {
                            let nom = if p.app.is_empty() {
                                crate::i18n::tr("Applications sans identifiant").to_string()
                            } else {
                                crate::portal_access::nom_de_l_application(&p.app, &self.apps)
                            };
                            let ligne = crate::tr!(
                                "{a} — {quoi} : {etat}",
                                a = nom,
                                quoi = ps::libellé_de(p),
                                etat = ps::texte_état(&ps::état(p))
                            );
                            liste = liste.push(
                                row![
                                    text(ligne)
                                        .font(self.font)
                                        .size(crate::ui::tokens::ts(13.0))
                                        .color(fg)
                                        .width(Length::Fill),
                                    self.focusable(
                                        button(
                                            text(crate::i18n::tr("Retirer"))
                                                .font(self.font)
                                                .size(crate::ui::tokens::ts(12.0)),
                                        )
                                        .padding([4, 8])
                                        .style(button::secondary)
                                        .on_press(wrap(Msg::Retirer(p.clone()))),
                                    ),
                                ]
                                .spacing(10)
                                .align_y(Alignment::Center),
                            );
                        }
                    }
                    Err(err) => {
                        liste = liste.push(petit(format!("✗ {err}"), fg));
                    }
                }
            }
            None => {
                qui = qui.push(petit(
                    crate::i18n::tr("Relevé des permissions…").to_string(),
                    dim,
                ));
            }
        }
        column![
            self.section("Permissions des applications"),
            text(
                "Les demandes des applications (caméra, position, capture…) et « Ouvrir avec » \
                 passent par le portail ; hyprdesk les sert au thème. Une permission retirée \
                 est redemandée à l'application la prochaine fois."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            self.field("Qui répond", "", qui.width(Length::Fill)),
            self.field("Permissions accordées", "", liste.width(Length::Fill)),
        ]
        .spacing(14)
        .into()
    }

    /// Section « Gestionnaire de fichiers » (MLG-369) : ce qui relie le
    /// gestionnaire choisi au bureau, et l'installation s'il n'y en a aucun.
    fn file_manager_section(&self) -> Element<'_, UiMsg> {
        let dim = self.ink().dim;
        let fg = self.ink().fg;
        let etat = self.panel.as_ref().and_then(|p| p.apps.fm.as_ref());
        let mut status = column![].spacing(2);
        let mut actions = row![].spacing(10);
        match etat {
            Some(e) => {
                for (ok, line) in crate::filemanager::lines(e) {
                    status = status.push(
                        text(format!("{} {line}", if ok { "✓" } else { "✗" }))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(if ok { dim } else { fg }),
                    );
                }
                let kind = e.id.as_deref().map(crate::filemanager::Kind::of);
                if !e.any_installed {
                    actions = actions.push(
                        self.focusable(
                            button(
                                text("Installer Thunar")
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0)),
                            )
                            .padding([4, 8])
                            .style(button::primary)
                            .on_press(wrap(Msg::FmInstall)),
                        ),
                    );
                } else if e.action.is_none()
                    && kind.is_some_and(|k| {
                        !matches!(
                            k,
                            crate::filemanager::Kind::Scout | crate::filemanager::Kind::Other
                        )
                    })
                {
                    actions = actions.push(
                        self.focusable(
                            button(
                                text("Ajouter « Coup d'œil » à son menu")
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0)),
                            )
                            .padding([4, 8])
                            .style(button::secondary)
                            .on_press(wrap(Msg::FmPose)),
                        ),
                    );
                }
            }
            None => {
                status = status.push(
                    text(crate::i18n::tr("Relevé du gestionnaire…"))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                );
            }
        }
        column![
            self.section("Gestionnaire de fichiers"),
            text(
                "Celui choisi pour « Fichiers » est relié au bureau : « Afficher dans le dossier » \
                 depuis la recherche de fichiers (Ctrl+Entrée), le Coup d'œil et les icônes du bureau ; \
                 « Coup d'œil » dans son menu contextuel. Ses fichiers touchés sont d'abord copiés \
                 (.avant-hyprdesk.bak)."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            status,
            actions,
        ]
        .spacing(10)
        .into()
    }

    /// Section « Dialogue de fichiers » : le choix, puis l'état du portail,
    /// de l'implémentation choisie, de Qt et des signets.
    fn file_dialog_section(&self) -> Element<'_, UiMsg> {
        let dim = self.ink().dim;
        let fg = self.ink().fg;
        let current = filedialog::choice(&self.cfg.general.file_dialog);
        let etat = self.panel.as_ref().and_then(|p| p.apps.dialog.as_ref());
        let mut choices = vec![DialogChoice {
            backend: None,
            label: crate::i18n::tr("Celui de chaque application").to_string(),
        }];
        // Seules les implémentations qui servent vraiment le dialogue sont
        // offertes (MLG-408) ; les autres sont dites, grisées, sous le choix.
        for b in Backend::ALL {
            let verdict = etat.map(|e| e.verdict(b));
            if verdict == Some(Ok(())) || current == Some(b) {
                choices.push(DialogChoice {
                    backend: Some(b),
                    label: match verdict {
                        Some(Ok(())) => crate::tr!("{l} (portail)", l = b.label()),
                        Some(Err(filedialog::Refus::NonInstalle)) | None => {
                            crate::tr!("{l} (non installé)", l = b.label())
                        }
                        Some(Err(_)) => crate::tr!("{l} (indisponible)", l = b.label()),
                    },
                });
            }
        }
        let selected = choices.iter().find(|c| c.backend == current).cloned();
        let mut status = column![].spacing(2);
        // Aucun choix fait : le défaut est dit (MLG-418).
        if let Some(line) = filedialog::default_line(&self.cfg.general.file_dialog) {
            status = status.push(
                text(format!("✓ {line}"))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        match etat {
            Some(e) => {
                for (ok, line) in filedialog::lines(e, current) {
                    status = status.push(
                        text(format!("{} {line}", if ok { "✓" } else { "✗" }))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(if ok { dim } else { fg }),
                    );
                }
            }
            None => {
                status = status.push(
                    text(crate::i18n::tr("Relevé du portail…"))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                );
            }
        }
        column![
            self.section("Dialogue de fichiers"),
            text(
                "Un seul dialogue d'ouverture et d'enregistrement pour GTK, Qt, Electron et Chromium, \
                 celui du portail choisi. Vaut pour les applications lancées ensuite ; \
                 les fichiers touchés sont d'abord copiés (.avant-hyprdesk.bak)."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            self.field(
                "Dialogue",
                "file_dialog",
                column![
                    self.choosable(
                        pick_list(choices, selected, |c: DialogChoice| wrap(Msg::Dialog(c.backend)))
                            .font(self.font)
                            .width(240)
                    ),
                    status,
                ]
                .spacing(6)
                .width(Length::Fill),
            ),
            self.field(
                "Arrière-plan",
                "dialog_backdrop",
                self.choosable(
                    pick_list(
                        crate::voile::Fond::ALL,
                        Some(crate::voile::Fond::of(&self.cfg.general.dialog_backdrop)),
                        |f| wrap(Msg::Backdrop(f)),
                    )
                    .font(self.font)
                    .width(240)
                ),
            ),
            text(
                "Derrière les dialogues d'ouverture et d'enregistrement : le bureau flouté, \
                 assombri, ou laissé tel quel."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        ]
        .spacing(14)
        .into()
    }

    pub(in crate::ui) fn apps_update(&mut self, msg: Msg) -> Task<UiMsg> {
        match msg {
            Msg::PermissionsLoaded(e) => {
                if let Some(p) = self.panel.as_mut() {
                    p.apps.permissions = Some(e);
                }
                Task::none()
            }
            Msg::Retirer(perm) => Task::perform(
                async move {
                    let r = crate::permission_store::retirer(&perm).await;
                    (perm, r)
                },
                |(perm, r)| {
                    match r {
                        Ok(()) => tracing::info!(
                            "{}",
                            crate::tr!(
                                "permission retirée : {a} ({t}/{i})",
                                a = perm.app.clone(),
                                t = perm.table.clone(),
                                i = perm.id.clone()
                            )
                        ),
                        Err(e) => {
                            tracing::warn!("{}", crate::tr!("permission non retirée : {e}", e = e));
                            crate::hypr::notify(3, 5000, &format!("hyprdesk : {e}"));
                        }
                    }
                    UiMsg::Noop
                },
            )
            .chain(load_permissions()),
            Msg::FmLoaded(e) => {
                if let Some(p) = self.panel.as_mut() {
                    p.apps.fm = Some(e);
                }
                Task::none()
            }
            Msg::FmPose => {
                let apps = self.settings.apps.clone();
                let cfg = self.cfg.clone();
                let list = self.apps.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || crate::filemanager::settle(&apps))
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r)
                    },
                    |res| {
                        match res {
                            Ok(Some(m)) => crate::hypr::notify(1, 6000, &format!("hyprdesk : {m}")),
                            Ok(None) => {}
                            Err(e) => {
                                tracing::warn!(
                                    "{}",
                                    crate::tr!("gestionnaire de fichiers : {e}", e = e)
                                );
                                crate::hypr::notify(3, 5000, &format!("hyprdesk : {e}"));
                            }
                        }
                        UiMsg::Noop
                    },
                )
                .chain(load_fm(cfg, list))
            }
            Msg::FmInstall => {
                let Some(argv) = crate::filemanager::install_argv(crate::launch::executable) else {
                    crate::hypr::notify(
                        1,
                        6000,
                        crate::i18n::tr(
                            "hyprdesk : installez un gestionnaire de fichiers (Thunar) avec celui de la distribution",
                        ),
                    );
                    return Task::none();
                };
                let quoted: Vec<String> = argv.iter().map(|a| crate::launch::sh_quote(a)).collect();
                // Le terminal reste ouvert après l'installation, le temps de lire.
                let script = format!(
                    "{}; printf '\\n%s' {}; read -r _",
                    quoted.join(" "),
                    crate::launch::sh_quote(crate::i18n::tr("Entrée pour fermer"))
                );
                let cmd = crate::launch::in_terminal(
                    &self.cfg.general.terminal,
                    &format!("sh -c {}", crate::launch::sh_quote(&script)),
                );
                self.run_from_desktop(cmd, false)
            }
            Msg::DialogLoaded(e) => {
                if let Some(p) = self.panel.as_mut() {
                    p.apps.dialog = Some(e);
                }
                Task::none()
            }
            Msg::Dialog(b) => {
                // Un choix qui ne servirait pas le dialogue n'est pas écrit
                // (MLG-408) : la raison est dite.
                if let Some(b) = b
                    && let Some(e) = self.panel.as_ref().and_then(|p| p.apps.dialog.as_ref())
                    && let Err(r) = e.verdict(b)
                {
                    let raison = filedialog::refus_texte(b, r, &e.desktops);
                    crate::hypr::notify(3, 5000, &format!("hyprdesk : {raison}"));
                    return Task::none();
                }
                let value = filedialog::value_of(b);
                self.settings.file_dialog = Some(value.clone());
                let saved = self.commit();
                let files = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let qt = std::env::var("QT_QPA_PLATFORMTHEME").ok();
                            filedialog::apply(&filedialog::Roots::from_env(), b, qt.as_deref())
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                    },
                    |res| {
                        match res {
                            Ok(done) => tracing::info!(
                                "{}",
                                crate::tr!(
                                    "dialogue de fichiers : {n} fichier(s) écrit(s)",
                                    n = done.len()
                                )
                            ),
                            Err(e) => {
                                tracing::warn!(
                                    "{}",
                                    crate::tr!("dialogue de fichiers : {e}", e = e)
                                );
                                crate::hypr::notify(3, 5000, &format!("hyprdesk : {e}"));
                            }
                        }
                        UiMsg::Noop
                    },
                )
                .chain(load_dialog(value));
                Task::batch([saved, files])
            }
            Msg::Backdrop(f) => {
                self.settings.dialog_backdrop = Some(f.value().to_string());
                self.commit()
            }
            Msg::SystemLoaded(m) => {
                if let Some(p) = self.panel.as_mut() {
                    p.apps.system = m;
                }
                Task::none()
            }
            Msg::Custom(r, v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.apps.custom.insert(r, v);
                }
                Task::none()
            }
            Msg::CustomSubmit(r) => {
                let v = self
                    .panel
                    .as_mut()
                    .and_then(|p| p.apps.custom.remove(&r))
                    .unwrap_or_default();
                if v.trim().is_empty() {
                    return Task::none();
                }
                self.update_inner(wrap(Msg::Pick(r, v.trim().to_string())))
            }
            Msg::UseSystem(r) => {
                self.settings.apps.remove(&r);
                let saved = self.commit();
                if r == "files" {
                    return Task::batch([saved, self.update_inner(wrap(Msg::FmPose))]);
                }
                saved
            }
            Msg::Pick(r, v) => {
                let v = v.trim_end_matches(".desktop").to_string();
                self.settings.apps.insert(r.clone(), v.clone());
                let saved = self.commit();
                let Some(role) = apps::role(&r) else {
                    return saved;
                };
                let system = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || apps::apply_system(role, &v))
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r)
                    },
                    |res| {
                        if let Err(e) = res {
                            tracing::warn!("{}", crate::tr!("application par défaut : {e}", e = e));
                            crate::hypr::notify(3, 5000, &format!("hyprdesk : {e}"));
                        }
                        UiMsg::Noop
                    },
                )
                .chain(load_system());
                // Le gestionnaire de fichiers choisi reçoit « Coup d'œil » (MLG-369).
                if r == "files" {
                    return Task::batch([saved, system, self.update_inner(wrap(Msg::FmPose))]);
                }
                Task::batch([saved, system])
            }
        }
    }
}
