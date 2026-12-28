//! Paquet intégré « Mots de passe » (MLG-44) : le trousseau myMFA, client
//! Linux de myMFA et alternative à gnome-keyring. État du coffre
//! (déverrouiller, verrouiller), création ou installation de la sauvegarde
//! du web, ouverture à la connexion (pam_mymfa), reprise du Secret Service
//! tenu par gnome-keyring (import de ses secrets, puis arrêt), et retour.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use crate::i18n::text;
use iced::widget::{button, column, container, row};
use iced::{Alignment, Color, Element, Length, Task};
use std::path::PathBuf;

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "passwords",
    label: "Mots de passe",
    icon: "system-lock-screen",
    summary: "Trousseau myMFA : codes 2FA, mots de passe, secrets des applications.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Passwords(m)))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub loaded: bool,
    /// gnome-keyring encore en service (socket systemd non masquée).
    pub gnome_keyring: bool,
    /// Qui tient org.freedesktop.secrets : (programme, pid).
    pub holder: Option<(String, u32)>,
    /// Lignes pam_mymfa posées dans /etc/pam.d/greetd.
    pub pam_mymfa: bool,
    pub mymfa_module: bool,
    /// Sauvegarde du web trouvée dans Téléchargements.
    pub backup: Option<PathBuf>,
    /// Reprise de gnome-keyring demandée, à confirmer.
    pub confirm: bool,
    pub busy: bool,
    pub outcome: Option<(bool, String)>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Box<State>),
    Unlock,
    Lock,
    /// Carte de création du coffre (avec la sauvegarde : sa reprise).
    Init(Option<PathBuf>),
    Confirm(bool),
    TakeOver,
    GiveBack,
    Done(Result<String, String>),
    /// Lanceur ouvert en mode `:2fa` ou `:mdp`.
    Search(&'static str),
    /// Fenêtre myMFA complète (MLG-46).
    Fenetre,
    LoginScreen,
}

fn read() -> State {
    let g = crate::greeter_setup::status();
    State {
        loaded: true,
        gnome_keyring: crate::mymfa::gnome_keyring_in_use(),
        holder: crate::mymfa::secret_service_holder(),
        pam_mymfa: g.pam_mymfa,
        mymfa_module: g.mymfa_module,
        backup: crate::mymfa::find_backup(),
        ..Default::default()
    }
}

pub fn load() -> Task<UiMsg> {
    Task::batch([
        Task::perform(
            async { tokio::task::spawn_blocking(read).await.unwrap_or_default() },
            |s| wrap(Msg::Loaded(Box::new(s))),
        ),
        Task::done(UiMsg::Mymfa(super::super::mymfa::MMsg::Refresh)),
    ])
}

impl App {
    fn pw_check<'a>(&self, ok: bool, label: &'a str, detail: String) -> Element<'a, UiMsg> {
        let fg = color(self.cfg.general.theme.fg, 1.0);
        let dim = self.ink().dim;
        let mark = if ok {
            crate::ui::tone::success()
        } else {
            crate::ui::tone::warning()
        };
        row![
            text(if ok { "●" } else { "○" })
                .size(crate::ui::tokens::ts(13.0))
                .color(mark),
            text(label)
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(fg),
            text(detail)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    fn pw_button<'a>(&self, label: &'a str, msg: Option<Msg>, busy: bool) -> Element<'a, UiMsg> {
        self.focusable_when(
            button(
                text(label)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
            )
            .padding([6, 14])
            .on_press_maybe(msg.clone().filter(|_| !busy).map(wrap)),
            msg.is_some() && !busy,
        )
    }

    pub(in crate::ui) fn passwords_page(&self) -> Element<'_, UiMsg> {
        let fg = color(self.cfg.general.theme.fg, 1.0);
        let dim = self.ink().dim;
        let warn = crate::ui::tone::warning();
        let Some(st) = self
            .panel
            .as_ref()
            .map(|p| &p.passwords)
            .filter(|s| s.loaded)
        else {
            return text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(dim)
                .into();
        };
        let m = &self.mfa;
        let small = |t: String, c: Color| -> Element<'_, UiMsg> {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(c)
                .into()
        };
        let mut col = column![self.section("Coffre myMFA")].spacing(10);
        col = col.push(self.pw_check(
            m.installed,
            "myMFA",
            if m.installed {
                crate::i18n::tr("client Linux installé (démon mymfa)").to_string()
            } else {
                crate::i18n::tr(
                    "client Linux absent : relancez ./scripts/install.sh, qui l'installe s'il a accès au dépôt privé mindlog.mymfa.clients (clé SSH, gh auth login, ou HYPRDESK_MYMFA_SRC=<copie des sources>) ; le détail est dans ~/.local/state/hyprdesk/install-*.log",
                )
                .to_string()
            },
        ));
        if !m.installed {
            return col.into();
        }
        if !m.vault {
            col = col.push(self.pw_check(
                false,
                "Coffre",
                crate::i18n::tr("pas encore de coffre sur cet ordinateur").to_string(),
            ));
            let mut actions =
                row![self.pw_button("Créer le coffre…", Some(Msg::Init(None)), st.busy)].spacing(8);
            if let Some(b) = &st.backup {
                actions = actions.push(self.pw_button(
                    "Reprendre la sauvegarde du web…",
                    Some(Msg::Init(Some(b.clone()))),
                    st.busy,
                ));
            }
            col = col.push(actions);
            col = col.push(small(
                match &st.backup {
                    Some(b) => crate::tr!(
                        "Sauvegarde trouvée : {f}. Le mot de passe du coffre est celui du web.",
                        f = b.display()
                    ),
                    None => crate::i18n::tr(
                        "Pour reprendre le coffre du web : exportez mymfa-vault.json \
                         (app.mymfa.mindlog.today → Réglages → Sauvegarde) dans Téléchargements.",
                    )
                    .to_string(),
                },
                dim,
            ));
        } else {
            col = col.push(self.pw_check(
                !m.locked,
                "Coffre",
                if m.locked {
                    crate::i18n::tr("verrouillé").to_string()
                } else {
                    crate::i18n::tr("ouvert : codes, mots de passe et secrets disponibles")
                        .to_string()
                },
            ));
            col = col.push(
                row![
                    if m.locked {
                        self.pw_button("Déverrouiller…", Some(Msg::Unlock), st.busy)
                    } else {
                        self.pw_button("Verrouiller", Some(Msg::Lock), st.busy)
                    },
                    self.pw_button("Fenêtre myMFA…", Some(Msg::Fenetre), st.busy),
                    self.pw_button("Codes 2FA (:2fa)", Some(Msg::Search(":2fa ")), st.busy),
                    self.pw_button("Mots de passe (:mdp)", Some(Msg::Search(":mdp ")), st.busy),
                ]
                .spacing(8)
                .wrap()
                .vertical_spacing(8),
            );
        }

        // Ouverture à la connexion.
        col = col.push(self.section("Connexion"));
        col = col.push(self.pw_check(
            st.pam_mymfa,
            "pam_mymfa",
            if st.pam_mymfa {
                crate::i18n::tr("l'écran de connexion de hyprdesk ouvre le coffre").to_string()
            } else if st.mymfa_module {
                crate::i18n::tr(
                    "module installé, pas encore dans l'écran de connexion : réécrire sa configuration",
                )
                .to_string()
            } else {
                crate::i18n::tr("module pam_mymfa non installé (en root : voir le README du client)")
                    .to_string()
            },
        ));
        col = col.push(self.pw_check(
            m.sealed,
            "À la connexion",
            if m.sealed {
                crate::i18n::tr("le coffre s'ouvre à la connexion, sans saisie").to_string()
            } else {
                crate::i18n::tr(
                    "un mot de passe sera demandé une dernière fois à la prochaine connexion, puis plus jamais",
                )
                .to_string()
            },
        ));
        if st.mymfa_module && !st.pam_mymfa {
            col = col.push(self.pw_button("Écran de connexion…", Some(Msg::LoginScreen), st.busy));
        }

        // Secret Service des applications.
        col = col.push(self.section("Trousseau des applications"));
        col = col.push(self.pw_check(
            m.secret_service,
            "Secret Service",
            if m.secret_service {
                crate::i18n::tr("tenu par myMFA : les applications y rangent leurs secrets")
                    .to_string()
            } else if st.gnome_keyring {
                crate::i18n::tr("tenu par gnome-keyring ; myMFA attend en file").to_string()
            } else {
                crate::i18n::tr("tenu par un autre programme ; myMFA attend en file").to_string()
            },
        ));
        // Pourquoi pas myMFA : qui tient le nom, et LYRA pour aider à corriger.
        if !m.secret_service {
            let holder = st
                .holder
                .as_ref()
                .filter(|(name, _)| name != "mymfa")
                .map(|(name, pid)| format!("{name} (pid {pid})"))
                .unwrap_or_else(|| crate::i18n::tr("Un autre programme").to_string());
            col = col.push(
                row![
                    text(crate::tr!(
                        "{h} tient le nom org.freedesktop.secrets : myMFA ne le prend que lorsqu'il se libère, d'où l'attente. Le reprendre importe d'abord ses secrets, ce qui demande le coffre myMFA ouvert.",
                        h = holder
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim)
                    .width(Length::Fill),
                    self.lyra_button(
                        crate::i18n::tr("Trousseau des applications"),
                        crate::mymfa::lyra_prompt(&holder, m),
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        if !m.secret_service && st.gnome_keyring {
            if !m.vault {
                col = col.push(
                    row![
                        small(
                            crate::i18n::tr(
                                "D'abord le coffre : il recevra les secrets de gnome-keyring.",
                            )
                            .to_string(),
                            warn,
                        ),
                        self.pw_button("Créer le coffre…", Some(Msg::Init(None)), st.busy),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
            } else if m.locked {
                col = col.push(
                    row![
                        small(
                            crate::i18n::tr(
                                "Pour reprendre gnome-keyring, le coffre myMFA doit être ouvert.",
                            )
                            .to_string(),
                            warn,
                        ),
                        self.pw_button("Déverrouiller…", Some(Msg::Unlock), st.busy),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
            } else if st.confirm {
                col = col.push(
                    container(
                        column![
                            text(crate::i18n::tr(
                                "Les secrets de gnome-keyring sont copiés dans le trousseau myMFA, \
                                 puis gnome-keyring est arrêté et masqué : myMFA prend sa place.",
                            ))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg),
                            small(
                                crate::i18n::tr(
                                    "gnome-keyring peut demander son mot de passe pendant l'import. \
                                     Ses fichiers (~/.local/share/keyrings) ne sont pas touchés : \
                                     le retour reste possible.",
                                )
                                .to_string(),
                                dim,
                            ),
                            row![
                                self.pw_button(
                                    "Reprendre gnome-keyring",
                                    Some(Msg::TakeOver),
                                    st.busy
                                ),
                                self.pw_button("Annuler", Some(Msg::Confirm(false)), st.busy),
                            ]
                            .spacing(8),
                        ]
                        .spacing(8),
                    )
                    .padding(12)
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Color { a: 0.08, ..warn }.into()),
                        border: iced::Border::default().rounded(10).color(warn).width(1),
                        ..Default::default()
                    }),
                );
            } else {
                col = col.push(self.pw_button(
                    "Remplacer gnome-keyring par myMFA…",
                    Some(Msg::Confirm(true)),
                    st.busy,
                ));
            }
        } else if m.secret_service && !st.gnome_keyring {
            col = col.push(self.pw_button("Revenir à gnome-keyring", Some(Msg::GiveBack), st.busy));
        }

        if st.busy {
            col = col.push(small(crate::i18n::tr("En cours…").to_string(), dim));
        }
        if let Some((ok, msg)) = &st.outcome {
            col = col.push(small(
                msg.clone(),
                if *ok {
                    crate::ui::tone::success()
                } else {
                    warn
                },
            ));
        }
        col.into()
    }

    pub(in crate::ui) fn passwords_update(&mut self, m: Msg) -> Task<UiMsg> {
        use super::super::mymfa::MMsg;
        // Programme des Réglages : la carte et la recherche sont au bureau.
        if self.fenetre {
            let commande = match &m {
                Msg::Fenetre => Some("open".to_string()),
                Msg::Unlock => Some("unlock".to_string()),
                Msg::Lock => Some("lock".to_string()),
                Msg::Init(None) => Some("setup".to_string()),
                Msg::Init(Some(p)) => Some(format!("setup {}", p.display())),
                Msg::Search(p) if p.starts_with(":2fa") => Some("codes".to_string()),
                Msg::Search(_) => Some("logins".to_string()),
                _ => None,
            };
            if let Some(c) = commande {
                return crate::ui::reglages::au_bureau(crate::control::Command::Mymfa(c));
            }
        }
        match m {
            Msg::Loaded(s) => {
                if let Some(p) = self.panel.as_mut() {
                    let keep = (p.passwords.confirm, p.passwords.outcome.take());
                    p.passwords = *s;
                    (p.passwords.confirm, p.passwords.outcome) = keep;
                }
                Task::none()
            }
            Msg::Fenetre => self.mfa_fenetre_open(),
            Msg::Unlock => self.mfa_update(MMsg::Ask),
            Msg::Lock => self.mfa_update(MMsg::Lock),
            Msg::Init(from) => self.mfa_update(MMsg::Setup(from)),
            Msg::Confirm(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.passwords.confirm = v;
                }
                Task::none()
            }
            Msg::TakeOver | Msg::GiveBack => {
                let take = matches!(m, Msg::TakeOver);
                if let Some(p) = self.panel.as_mut() {
                    p.passwords.busy = true;
                    p.passwords.confirm = false;
                    p.passwords.outcome = None;
                }
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            if take {
                                crate::mymfa::take_over_gnome_keyring().map(|()| {
                                    crate::i18n::tr(
                                        "myMFA tient le trousseau ; réécrivez la configuration de \
                                         l'écran de connexion pour retirer gnome-keyring.",
                                    )
                                    .to_string()
                                })
                            } else {
                                crate::mymfa::give_back_to_gnome_keyring().map(|()| {
                                    crate::i18n::tr("gnome-keyring est rétabli.").to_string()
                                })
                            }
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| wrap(Msg::Done(r)),
                )
            }
            Msg::Done(r) => {
                if let Some(p) = self.panel.as_mut() {
                    p.passwords.busy = false;
                    p.passwords.outcome = Some(match r {
                        Ok(m) => (true, m),
                        Err(e) => (false, e),
                    });
                }
                load()
            }
            Msg::Search(prefix) => {
                let close = self.close_panel();
                Task::batch([close, self.open_search_with(prefix)])
            }
            Msg::LoginScreen => self.panel_update(PanelMsg::Tab("login")),
        }
    }
}
