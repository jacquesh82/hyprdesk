//! Paquet intégré « Comptes Internet » (MLG-487) : le volet des Réglages
//! Système de macOS. Les comptes en ligne dont hyprdesk se sert ; le
//! premier est Mindlog.ID, l'identité de la plateforme mindlog.
//!
//! La connexion est un flux OAuth 2.1 / OpenID Connect natif
//! (`crate::mindlog_id`) : la page de consentement de l'IdP s'ouvre dans le
//! navigateur, où la session mindlog est souvent déjà ouverte ; rien ne se
//! tape dans hyprdesk. Le jeton de rafraîchissement va au trousseau
//! (Secret Service), l'identité vient de `userinfo`.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Border, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::mindlog_id::{self as mid, Compte, Etat};

pub const INFO: PluginInfo = PluginInfo {
    id: "accounts",
    label: "Comptes Internet",
    icon: "hyprdesk-internet-accounts",
    summary: "Comptes en ligne de hyprdesk : Mindlog.ID, l'identité de la plateforme mindlog.",
    builtin: true,
};

/// Côté du disque du compte.
const DISQUE: f32 = 40.0;

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Accounts(m)))
}

/// Une connexion en cours : l'arrêt, et la page ouverte dans le navigateur.
#[derive(Debug, Clone)]
pub struct Waiting {
    pub stop: Arc<AtomicBool>,
    pub page: Arc<Mutex<Option<String>>>,
}

impl PartialEq for Waiting {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Waiting {
    fn page(&self) -> Option<String> {
        self.page.lock().ok().and_then(|p| p.clone())
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub loaded: bool,
    pub etat: Etat,
    /// `secret-tool` et `curl` présents.
    pub keyring: bool,
    pub curl: bool,
    pub waiting: Option<Waiting>,
    /// « Se déconnecter » armé.
    pub confirm_out: bool,
    pub busy: bool,
    pub issue: Option<(bool, String)>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Box<Etat>, bool, bool),
    SignIn,
    SignedIn(Result<Compte, String>),
    Cancel,
    Reopen,
    Check,
    Checked(Result<Compte, String>),
    SignOutAsk(bool),
    SignOut,
    SignedOut(Result<(), String>),
    OpenAccount,
}

pub fn load() -> Task<UiMsg> {
    Task::perform(
        async {
            let e = mid::état().await;
            let (k, c) = tokio::task::spawn_blocking(|| {
                (
                    crate::launch::executable("secret-tool"),
                    crate::launch::executable("curl"),
                )
            })
            .await
            .unwrap_or((false, false));
            (e, k, c)
        },
        |(e, k, c)| wrap(Msg::Loaded(Box::new(e), k, c)),
    )
}

/// Le libellé d'un scope mindlog, mot pour mot celui de l'écran de
/// consentement de l'IdP ; `None` pour les scopes OpenID.
pub fn scope_label(s: &str) -> Option<&'static str> {
    Some(match s {
        "mindlog:profile" => "Profil — identité, attributs et tags",
        "mindlog:agenda" => "Agenda — vos événements",
        "mindlog:availability" => "Disponibilités — vos créneaux libres",
        "mindlog:meetings" => "Rendez-vous — demandes de RDV",
        "mindlog:relations" => "Relations — contacts et groupes",
        _ => return None,
    })
}

fn date(t: i64) -> Option<String> {
    let d = chrono::DateTime::from_timestamp(t, 0)?.with_timezone(&chrono::Local);
    Some(d.format("%Y-%m-%d %H:%M").to_string())
}

impl App {
    pub(in crate::ui) fn accounts_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let Some(s) = self
            .panel
            .as_ref()
            .map(|p| &p.accounts)
            .filter(|s| s.loaded)
        else {
            return crate::i18n::text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.dim)
                .into();
        };
        let tr = |t: &str| crate::i18n::tr(t).to_string();
        let small = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let warn = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(crate::ui::tone::warning())
                .width(Length::Fill)
        };
        let btn = |label: &str,
                   m: Option<UiMsg>,
                   style: fn(&iced::Theme, button::Status) -> button::Style| {
            self.focusable(
                button(
                    text(crate::i18n::tr(label).to_string())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 12])
                .style(style)
                .on_press_maybe(m),
            )
        };
        let idle = !s.busy && s.waiting.is_none();
        let ready = s.keyring && s.curl;
        let mut col = column![].spacing(10);
        if let Some((ok, m)) = &s.issue {
            col = col.push(if *ok {
                small(m.clone())
            } else {
                warn(m.clone())
            });
        }

        col = col.push(self.section("Mindlog.ID"));
        let disque = |nom: &str| -> Element<'_, UiMsg> {
            let accent = ink.accent;
            container(
                text(crate::compte::initiale(nom))
                    .font(self.title_font())
                    .size(DISQUE * 0.45)
                    .color(iced::Color::WHITE),
            )
            .center(DISQUE)
            .style(move |_| container::Style {
                background: Some(accent.into()),
                border: Border::default().rounded(DISQUE / 2.0),
                ..Default::default()
            })
            .into()
        };
        if !s.keyring {
            col = col.push(warn(tr(
                "secret-tool manque (paquet libsecret) : le jeton de connexion ne peut pas aller au trousseau.",
            )));
        }
        if !s.curl {
            col = col.push(warn(tr(
                "curl manque : hyprdesk ne peut pas joindre Mindlog.ID.",
            )));
        }

        if let Some(w) = &s.waiting {
            col = col.push(small(tr(
                "Autorisez hyprdesk dans la page de Mindlog.ID ouverte dans le navigateur : la connexion se termine d'elle-même.",
            )));
            col = col.push(
                row![
                    btn(
                        "Rouvrir la page",
                        w.page().map(|_| wrap(Msg::Reopen)),
                        button::secondary
                    ),
                    btn("Annuler", Some(wrap(Msg::Cancel)), button::secondary),
                ]
                .spacing(10),
            );
            return col.into();
        }

        match &s.etat {
            Etat::Inconnu => col = col.push(small(tr("Lecture…"))),
            Etat::Déconnecté => {
                col = col.push(small(tr(
                    "Mindlog.ID est l'identité de la plateforme mindlog. La page de connexion s'ouvre dans le navigateur ; si une session mindlog y est déjà ouverte, un clic sur « Autoriser » suffit. Rien ne se tape dans hyprdesk.",
                )));
                col = col.push(btn(
                    "Se connecter avec Mindlog.ID…",
                    (idle && ready).then(|| wrap(Msg::SignIn)),
                    button::primary,
                ));
            }
            Etat::Connecté(c) | Etat::ÀReconnecter(c) => {
                let lost = matches!(s.etat, Etat::ÀReconnecter(_));
                let mut who = column![
                    text(c.handle.clone())
                        .font(self.title_font())
                        .size(crate::ui::tokens::ts(13.0))
                        .color(ink.fg)
                ]
                .spacing(2);
                let mut info: Vec<String> = Vec::new();
                if let Some(e) = &c.email {
                    info.push(if c.email_vérifié {
                        e.clone()
                    } else {
                        crate::tr!("{e} (non vérifiée)", e = e.clone())
                    });
                }
                if let Some(d) = date(c.connecté_le) {
                    info.push(crate::tr!("connecté le {d}", d = d));
                }
                if !info.is_empty() {
                    who = who.push(small(info.join(" · ")));
                }
                col = col.push(
                    row![disque(&c.handle), who.width(Length::Fill)]
                        .spacing(12)
                        .align_y(Alignment::Center),
                );
                if lost {
                    col = col.push(warn(tr(
                        "Connexion à refaire : le jeton a expiré (60 jours sans usage) ou l'accès a été retiré sur l'écran du compte.",
                    )));
                } else {
                    let granted: Vec<String> = c
                        .scope
                        .split_whitespace()
                        .filter_map(scope_label)
                        .map(tr)
                        .collect();
                    if !granted.is_empty() {
                        col = col.push(small(crate::tr!(
                            "Accès accordés : {a}.",
                            a = granted.join(", ")
                        )));
                    }
                }
                let mut actions = row![].spacing(10);
                if lost {
                    actions = actions.push(btn(
                        "Se reconnecter…",
                        (idle && ready).then(|| wrap(Msg::SignIn)),
                        button::primary,
                    ));
                } else {
                    actions = actions.push(btn(
                        "Vérifier",
                        idle.then(|| wrap(Msg::Check)),
                        button::secondary,
                    ));
                }
                if s.confirm_out {
                    actions = actions
                        .push(btn(
                            "Se déconnecter vraiment",
                            idle.then(|| wrap(Msg::SignOut)),
                            button::danger,
                        ))
                        .push(btn(
                            "Annuler",
                            Some(wrap(Msg::SignOutAsk(false))),
                            button::secondary,
                        ));
                } else {
                    actions = actions.push(btn(
                        if lost { "Oublier" } else { "Se déconnecter" },
                        idle.then(|| wrap(Msg::SignOutAsk(true))),
                        button::secondary,
                    ));
                }
                actions = actions.push(btn(
                    "Gérer le compte…",
                    Some(wrap(Msg::OpenAccount)),
                    button::secondary,
                ));
                col = col.push(actions);
                col = col.push(small(tr(
                    "Se déconnecter révoque le jeton de hyprdesk chez Mindlog.ID et l'efface du trousseau. Les sessions du navigateur et les applications connectées se gèrent sur l'écran du compte.",
                )));
            }
        }
        col = col.push(small(tr(
            "hyprdesk est un client OAuth 2.1 / OpenID Connect de idp.mindlog.today : il ne demande que le profil, et chaque module qui aura besoin de plus (agenda, relations…) le demandera à son arrivée. Le jeton de rafraîchissement est rangé dans le trousseau (Secret Service), le jeton d'accès reste en mémoire.",
        )));
        col.into()
    }

    pub(in crate::ui) fn accounts_update(&mut self, m: Msg) -> Task<UiMsg> {
        let Some(p) = self.panel.as_mut() else {
            return Task::none();
        };
        let s = &mut p.accounts;
        match m {
            Msg::Loaded(e, k, c) => {
                s.loaded = true;
                s.etat = *e;
                s.keyring = k;
                s.curl = c;
                s.busy = false;
                Task::none()
            }
            Msg::SignIn => {
                let w = Waiting {
                    stop: Arc::new(AtomicBool::new(false)),
                    page: Arc::new(Mutex::new(None)),
                };
                let (stop, page) = (w.stop.clone(), w.page.clone());
                s.waiting = Some(w);
                s.issue = None;
                s.confirm_out = false;
                Task::perform(
                    mid::connecter(stop, move |url| {
                        if let Ok(mut p) = page.lock() {
                            *p = Some(url.to_string());
                        }
                        let _ = crate::launch::open_path(std::path::Path::new(url));
                    }),
                    |r| wrap(Msg::SignedIn(r)),
                )
            }
            Msg::SignedIn(r) => {
                // Annulé entre-temps : l'issue ne compte plus.
                if s.waiting.take().is_none() {
                    return load();
                }
                s.issue = Some(match r {
                    Ok(c) => (
                        true,
                        crate::tr!("Connecté à Mindlog.ID : {h}.", h = c.handle),
                    ),
                    Err(e) => (false, e),
                });
                load()
            }
            Msg::Cancel => {
                if let Some(w) = s.waiting.take() {
                    w.stop.store(true, Ordering::Relaxed);
                }
                Task::none()
            }
            Msg::Reopen => {
                if let Some(u) = s.waiting.as_ref().and_then(Waiting::page) {
                    let _ = crate::launch::open_path(std::path::Path::new(&u));
                }
                Task::none()
            }
            Msg::Check => {
                s.busy = true;
                Task::perform(mid::vérifier(), |r| wrap(Msg::Checked(r)))
            }
            Msg::Checked(r) => {
                s.issue = Some(match r {
                    Ok(c) => (true, crate::tr!("Connexion vérifiée : {h}.", h = c.handle)),
                    Err(e) => (false, e),
                });
                load()
            }
            Msg::SignOutAsk(v) => {
                s.confirm_out = v;
                Task::none()
            }
            Msg::SignOut => {
                s.confirm_out = false;
                s.busy = true;
                Task::perform(mid::déconnecter(), |r| wrap(Msg::SignedOut(r)))
            }
            Msg::SignedOut(r) => {
                s.issue = Some(match r {
                    Ok(()) => (
                        true,
                        crate::i18n::tr("Déconnecté de Mindlog.ID.").to_string(),
                    ),
                    Err(e) => (false, e),
                });
                load()
            }
            Msg::OpenAccount => {
                let _ = crate::launch::open_path(std::path::Path::new(mid::PAGE_COMPTE));
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libellés_des_scopes() {
        assert!(scope_label("mindlog:profile").is_some());
        assert!(scope_label("openid").is_none());
        assert!(scope_label("mindlog:account.write").is_none());
    }
}
