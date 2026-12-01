//! Paquet intégré « Utilisateurs et groupes » (MLG-486) : le volet des
//! Réglages Système de macOS. Les comptes de la machine, leur nom, leur
//! avatar, leur type et leur mot de passe ; les groupes et qui y figure.
//!
//! Aligné sur freedesktop (`crate::users`) : les comptes sont ceux
//! d'AccountsService (`org.freedesktop.Accounts`), que lisent aussi les
//! écrans de connexion et la carte du portail Account ; ses gestes passent
//! par polkit, donc par l'agent de hyprdesk. Les sessions ouvertes viennent
//! de systemd-logind, les groupes de `/etc/group` (changés par `gpasswd`,
//! `groupadd` et `groupdel` sous pkexec). Sans AccountsService, la liste se
//! lit dans passwd et les comptes ne se changent pas d'ici.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::path::PathBuf;

use iced::widget::{button, column, container, image, row, text, text_input};
use iced::{Alignment, Border, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::users::{Etat, Source, Utilisateur};

pub const INFO: PluginInfo = PluginInfo {
    id: "users",
    label: "Utilisateurs et groupes",
    icon: "hyprdesk-users",
    summary: "Comptes de la machine : nom, avatar, administrateur, mot de passe, groupes.",
    builtin: true,
};

/// Côté de l'avatar d'une rangée.
const AVATAR: f32 = 40.0;
/// Côté de la vignette calculée.
const VIGNETTE: u32 = 96;
/// Longueur la plus courte d'un mot de passe proposé.
pub const MDP_MIN: usize = 8;

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Users(m)))
}

#[derive(Debug, Clone, Default)]
pub struct State {
    pub loaded: bool,
    pub etat: Etat,
    /// Vignettes des avatars, par uid.
    pub avatars: Vec<(u32, image::Handle)>,
    /// Le compte ouvert en détail.
    pub selected: Option<u32>,
    /// Champs du compte ouvert.
    pub name: String,
    pub pw1: String,
    pub pw2: String,
    /// « Supprimer » armé.
    pub confirm_delete: bool,
    /// Formulaire d'ajout de compte ouvert, et ses champs.
    pub adding: bool,
    pub new_name: String,
    pub new_login: String,
    /// L'identifiant a été saisi : il ne suit plus le nom complet.
    pub new_login_edited: bool,
    pub new_pw1: String,
    pub new_pw2: String,
    pub new_admin: bool,
    /// Nouveau groupe.
    pub group_name: String,
    /// Suppression de groupe armée.
    pub confirm_group: Option<String>,
    /// Un geste attend son autorisation ou sa réponse.
    pub busy: bool,
    /// Issue du dernier geste : (réussi, message).
    pub issue: Option<(bool, String)>,
}

// Les vignettes n'entrent pas dans la comparaison des états (cache).
impl PartialEq for State {
    fn eq(&self, o: &Self) -> bool {
        self.loaded == o.loaded
            && self.etat == o.etat
            && self.selected == o.selected
            && self.name == o.name
            && self.pw1 == o.pw1
            && self.pw2 == o.pw2
            && self.confirm_delete == o.confirm_delete
            && self.adding == o.adding
            && self.new_name == o.new_name
            && self.new_login == o.new_login
            && self.new_pw1 == o.new_pw1
            && self.new_pw2 == o.new_pw2
            && self.new_admin == o.new_admin
            && self.group_name == o.group_name
            && self.confirm_group == o.confirm_group
            && self.busy == o.busy
            && self.issue == o.issue
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Box<Etat>, Vec<(u32, image::Handle)>),
    Select(u32),
    Close,
    Name(String),
    SaveName,
    PickAvatar,
    AvatarPicked(Option<PathBuf>),
    Admin(bool),
    Locked(bool),
    Pw1(String),
    Pw2(String),
    SavePw,
    Member(String, bool),
    DeleteAsk,
    DeleteCancel,
    /// Supprimer le compte ; `true` : son dossier personnel aussi.
    Delete(bool),
    AddOpen(bool),
    NewName(String),
    NewLogin(String),
    NewPw1(String),
    NewPw2(String),
    NewAdmin(bool),
    Create,
    Created(Result<String, String>),
    GroupName(String),
    CreateGroup,
    DeleteGroupAsk(Option<String>),
    DeleteGroup(String),
    /// Un geste fini : relire.
    Done(Result<(), String>, &'static str),
}

/// Lit comptes, groupes et vignettes hors du fil de l'interface.
pub fn load() -> Task<UiMsg> {
    Task::perform(
        async {
            let e = crate::users::lire().await;
            let chemins: Vec<(u32, PathBuf)> = e
                .utilisateurs
                .iter()
                .filter_map(|u| u.avatar.clone().map(|a| (u.uid, a)))
                .collect();
            let v = tokio::task::spawn_blocking(move || {
                chemins
                    .into_iter()
                    .filter_map(|(uid, p)| crate::compte::vignette(&p, VIGNETTE).map(|h| (uid, h)))
                    .collect()
            })
            .await
            .unwrap_or_default();
            (e, v)
        },
        |(e, v)| wrap(Msg::Loaded(Box::new(e), v)),
    )
}

/// Un geste, puis relecture.
fn run<F>(f: F, ok: &'static str) -> Task<UiMsg>
where
    F: std::future::Future<Output = Result<(), String>> + Send + 'static,
{
    Task::perform(f, move |r| wrap(Msg::Done(r, ok)))
}

/// Ce qui empêche d'enregistrer un mot de passe, `None` s'il convient.
pub fn pw_problem(a: &str, b: &str) -> Option<&'static str> {
    if a.is_empty() {
        Some("Saisissez le mot de passe.")
    } else if a.chars().count() < MDP_MIN {
        Some("8 caractères au moins.")
    } else if a != b {
        Some("Les deux saisies diffèrent.")
    } else {
        None
    }
}

/// La dernière connexion, en clair.
fn last_login(t: Option<i64>) -> Option<String> {
    let t = t?;
    let d = chrono::DateTime::from_timestamp(t, 0)?.with_timezone(&chrono::Local);
    Some(d.format("%Y-%m-%d %H:%M").to_string())
}

impl App {
    fn users_state(&self) -> Option<&State> {
        self.panel.as_ref().map(|p| &p.users).filter(|s| s.loaded)
    }

    /// L'avatar d'un compte, sa vignette ou son initiale.
    fn users_avatar(&self, u: &Utilisateur, side: f32) -> Element<'_, UiMsg> {
        let s = self.users_state();
        let ink = self.ink();
        match s.and_then(|s| s.avatars.iter().find(|(id, _)| *id == u.uid)) {
            Some((_, h)) => image(h.clone())
                .width(side)
                .height(side)
                .content_fit(iced::ContentFit::Cover)
                .border_radius(side / 2.0)
                .into(),
            None => {
                let accent = ink.accent;
                container(
                    text(crate::compte::initiale(u.nom_montré()))
                        .font(self.title_font())
                        .size(side * 0.45)
                        .color(iced::Color::WHITE),
                )
                .center(side)
                .style(move |_| container::Style {
                    background: Some(accent.into()),
                    border: Border::default().rounded(side / 2.0),
                    ..Default::default()
                })
                .into()
            }
        }
    }

    pub(in crate::ui) fn users_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let Some(s) = self.users_state() else {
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
        let editable = s.etat.source == Source::AccountsService;
        let idle = !s.busy;
        let mut col = column![].spacing(10);

        if s.busy {
            col = col.push(small(tr(
                "Autorisation demandée : répondez à la fenêtre d'authentification.",
            )));
        }
        if let Some((ok, m)) = &s.issue {
            col = col.push(
                text(m.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(if *ok {
                        ink.fg
                    } else {
                        crate::ui::tone::warning()
                    })
                    .width(Length::Fill),
            );
        }
        if !editable {
            col = col.push(
                text(tr(
                    "AccountsService n'est pas installé : la liste vient de passwd, et les comptes ne se changent pas d'ici (paquet accountsservice).",
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(crate::ui::tone::warning())
                .width(Length::Fill),
            );
        }

        // Comptes.
        col = col.push(self.section("Comptes"));
        for u in &s.etat.utilisateurs {
            let mut qui = column![
                text(u.nom_montré().to_string())
                    .font(self.title_font())
                    .size(crate::ui::tokens::ts(13.0))
                    .color(ink.fg)
            ]
            .spacing(2);
            let mut détails: Vec<String> = Vec::new();
            if u.nom_montré() != u.identifiant {
                détails.push(u.identifiant.clone());
            }
            détails.push(tr(if u.admin {
                "Administrateur"
            } else {
                "Standard"
            }));
            if u.courant {
                détails.push(tr("vous"));
            } else if u.connecté {
                détails.push(tr("connecté"));
            }
            if u.verrouillé {
                détails.push(tr("verrouillé"));
            }
            qui = qui.push(small(détails.join(" · ")));
            let open = s.selected == Some(u.uid);
            let head = row![
                self.users_avatar(u, AVATAR),
                qui.width(Length::Fill),
                btn(
                    if open { "Fermer" } else { "Ouvrir" },
                    Some(wrap(if open { Msg::Close } else { Msg::Select(u.uid) })),
                    button::secondary,
                ),
            ]
            .spacing(12)
            .align_y(Alignment::Center);
            col = col.push(head);
            if open {
                col = col.push(self.users_detail(s, u, editable, idle));
            }
        }

        // Ajouter un compte.
        if editable {
            if s.adding {
                col = col.push(self.section("Nouveau compte"));
                let input = |ph: &str, v: &str, f: fn(String) -> Msg, secure: bool| {
                    self.focusable(
                        text_input(crate::i18n::tr(ph), v)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .padding(6)
                            .secure(secure)
                            .width(Length::Fixed(260.0))
                            .on_input(move |x| wrap(f(x))),
                    )
                };
                col = col.push(self.field(
                    "Nom complet",
                    "",
                    input("Camille Martin", &s.new_name, Msg::NewName, false),
                ));
                col = col.push(self.field(
                    "Identifiant",
                    "",
                    input("camille", &s.new_login, Msg::NewLogin, false),
                ));
                col = col.push(self.field(
                    "Mot de passe",
                    "",
                    input("", &s.new_pw1, Msg::NewPw1, true),
                ));
                col =
                    col.push(self.field("Confirmer", "", input("", &s.new_pw2, Msg::NewPw2, true)));
                col = col.push(
                    self.field(
                        "Administrateur",
                        "",
                        self.focusable(
                            self.toggle(s.new_admin)
                                .on_toggle(|v| wrap(Msg::NewAdmin(v))),
                        ),
                    ),
                );
                let login_ok = crate::users::nom_valide(&s.new_login)
                    && !s
                        .etat
                        .utilisateurs
                        .iter()
                        .any(|u| u.identifiant == s.new_login);
                let pw = pw_problem(&s.new_pw1, &s.new_pw2);
                let why = if s.new_login.is_empty() {
                    None
                } else if !login_ok {
                    Some(tr(
                        "Identifiant pris ou invalide : minuscules, chiffres, - et _, une lettre d'abord.",
                    ))
                } else if !s.new_pw1.is_empty() {
                    pw.map(tr)
                } else {
                    None
                };
                if let Some(w) = why {
                    col = col.push(small(w));
                }
                let ready = login_ok && pw.is_none() && idle;
                col = col.push(
                    row![
                        btn(
                            "Créer le compte",
                            ready.then(|| wrap(Msg::Create)),
                            button::primary
                        ),
                        btn(
                            "Annuler",
                            Some(wrap(Msg::AddOpen(false))),
                            button::secondary
                        ),
                    ]
                    .spacing(10),
                );
                col = col.push(small(tr(
                    "Le compte est créé par AccountsService, avec son dossier personnel ; un administrateur entre dans le groupe d'administration de la machine.",
                )));
            } else {
                col = col.push(btn(
                    "Ajouter un compte…",
                    idle.then(|| wrap(Msg::AddOpen(true))),
                    button::secondary,
                ));
            }
        }

        if !s.etat.connexion_auto.is_empty() {
            col = col.push(small(crate::tr!(
                "Ouverture de session automatique (GDM, LightDM) : {who}.",
                who = s.etat.connexion_auto.join(", ")
            )));
        }

        // Groupes.
        col = col.push(self.section("Groupes"));
        if s.etat.groupes.is_empty() {
            col = col.push(small(tr("Aucun groupe de personnes sur cette machine.")));
        }
        for g in &s.etat.groupes {
            let membres = if g.membres.is_empty() {
                tr("aucun membre")
            } else {
                g.membres.join(", ")
            };
            let mut info = column![
                text(g.nom.clone())
                    .font(self.title_font())
                    .size(crate::ui::tokens::ts(13.0))
                    .color(ink.fg)
            ]
            .spacing(2);
            if let Some(r) = crate::users::rôle_du_groupe(&g.nom) {
                info = info.push(small(tr(r)));
            }
            info = info.push(small(membres));
            let mut line = row![info.width(Length::Fill)]
                .spacing(10)
                .align_y(Alignment::Center);
            if !g.système {
                if s.confirm_group.as_deref() == Some(g.nom.as_str()) {
                    line = line
                        .push(btn(
                            "Supprimer vraiment",
                            idle.then(|| wrap(Msg::DeleteGroup(g.nom.clone()))),
                            button::danger,
                        ))
                        .push(btn(
                            "Annuler",
                            Some(wrap(Msg::DeleteGroupAsk(None))),
                            button::secondary,
                        ));
                } else {
                    line = line.push(btn(
                        "Supprimer",
                        idle.then(|| wrap(Msg::DeleteGroupAsk(Some(g.nom.clone())))),
                        button::secondary,
                    ));
                }
            }
            col = col.push(line);
        }
        let group_ok = crate::users::nom_valide(&s.group_name)
            && !s.etat.groupes.iter().any(|g| g.nom == s.group_name);
        col = col.push(
            row![
                self.focusable(
                    text_input(crate::i18n::tr("nouveau groupe"), &s.group_name)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .padding(6)
                        .width(Length::Fixed(200.0))
                        .on_input(|v| wrap(Msg::GroupName(v)))
                        .on_submit_maybe((group_ok && idle).then(|| wrap(Msg::CreateGroup))),
                ),
                btn(
                    "Créer le groupe",
                    (group_ok && idle).then(|| wrap(Msg::CreateGroup)),
                    button::secondary,
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        col = col.push(small(tr(
            "Les groupes ouvrent des droits sur la machine : imprimantes, ports série, machines virtuelles… Ils se changent par gpasswd, groupadd et groupdel, après autorisation ; une appartenance prend effet à la prochaine ouverture de session.",
        )));
        col = col.push(small(tr(
            "Comptes et avatars sont ceux d'AccountsService (org.freedesktop.Accounts) : les écrans de connexion, l'écran de verrouillage et les applications qui demandent votre nom (portail Account) les lisent. Chaque changement passe par polkit, donc par la fenêtre d'authentification de hyprdesk.",
        )));
        col.into()
    }

    /// Le détail d'un compte ouvert : nom, avatar, type, mot de passe,
    /// groupes, suppression.
    fn users_detail<'a>(
        &'a self,
        s: &'a State,
        u: &'a Utilisateur,
        editable: bool,
        idle: bool,
    ) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let tr = |t: &str| crate::i18n::tr(t).to_string();
        let small = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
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
        let mut d = column![].spacing(10);
        let mut info: Vec<String> = vec![crate::tr!(
            "Dossier : {d}",
            d = u.dossier.display().to_string()
        )];
        if let Some(t) = last_login(u.dernière_connexion) {
            info.push(crate::tr!("Dernière connexion : {t}", t = t));
        }
        d = d.push(small(info.join(" · ")));

        if editable {
            let name_changed = s.name.trim() != u.nom.trim();
            d = d.push(
                self.field(
                    "Nom complet",
                    "",
                    row![
                        self.focusable(
                            text_input(&u.identifiant, &s.name)
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .padding(6)
                                .width(Length::Fixed(240.0))
                                .on_input(|v| wrap(Msg::Name(v)))
                                .on_submit_maybe(
                                    (name_changed && idle).then(|| wrap(Msg::SaveName))
                                ),
                        ),
                        btn(
                            "Enregistrer",
                            (name_changed && idle).then(|| wrap(Msg::SaveName)),
                            button::secondary
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                ),
            );
        }
        // L'avatar : par AccountsService, ou `~/.face` pour soi.
        if editable || u.courant {
            d = d.push(
                self.field(
                    "Avatar",
                    "",
                    row![
                        self.users_avatar(u, 56.0),
                        btn(
                            "Choisir une image…",
                            idle.then(|| wrap(Msg::PickAvatar)),
                            button::secondary
                        ),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                ),
            );
        }
        if editable {
            let admins = s.etat.utilisateurs.iter().filter(|x| x.admin).count();
            // Le dernier administrateur ne se retire pas son droit.
            let last_admin = u.admin && admins <= 1;
            if last_admin {
                d = d.push(self.field(
                    "Administrateur",
                    "",
                    small(tr(
                        "Oui, seul administrateur de la machine : il garde ce droit tant qu'aucun autre compte ne l'a.",
                    )),
                ));
            } else {
                d = d.push(
                    self.field(
                        "Administrateur",
                        "",
                        self.focusable(
                            self.toggle(u.admin)
                                .on_toggle_maybe(idle.then_some(|v| wrap(Msg::Admin(v)))),
                        ),
                    ),
                );
            }
            if !u.courant {
                d = d.push(
                    self.field(
                        "Connexion refusée (compte verrouillé)",
                        "",
                        self.focusable(
                            self.toggle(u.verrouillé)
                                .on_toggle_maybe(idle.then_some(|v| wrap(Msg::Locked(v)))),
                        ),
                    ),
                );
            }

            // Mot de passe.
            let pw = pw_problem(&s.pw1, &s.pw2);
            let input = |ph: &str, v: &'a str, f: fn(String) -> Msg| {
                self.focusable(
                    text_input(crate::i18n::tr(ph), v)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .padding(6)
                        .secure(true)
                        .width(Length::Fixed(200.0))
                        .on_input(move |x| wrap(f(x))),
                )
            };
            d = d.push(
                self.field(
                    if u.sans_mot_de_passe {
                        "Mot de passe (aucun pour l'instant)"
                    } else {
                        "Nouveau mot de passe"
                    },
                    "",
                    row![
                        input("nouveau", &s.pw1, Msg::Pw1),
                        input("à confirmer", &s.pw2, Msg::Pw2),
                        btn(
                            "Changer",
                            (pw.is_none() && idle).then(|| wrap(Msg::SavePw)),
                            button::secondary
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                ),
            );
            if !s.pw1.is_empty()
                && let Some(p) = pw
            {
                d = d.push(small(tr(p)));
            }
        }

        // Groupes du compte.
        if !s.etat.groupes.is_empty() {
            d = d.push(
                text(tr("Groupes"))
                    .font(self.title_font())
                    .size(crate::ui::tokens::ts(13.0))
                    .color(ink.fg),
            );
            for g in &s.etat.groupes {
                let member = u.groupes.contains(&g.nom);
                // L'administration se règle par le type du compte, plus haut.
                if editable && s.etat.groupe_admin.as_deref() == Some(g.nom.as_str()) {
                    continue;
                }
                let label = match crate::users::rôle_du_groupe(&g.nom) {
                    Some(r) => crate::tr!("{g} — {r}", g = g.nom.clone(), r = tr(r)),
                    None => g.nom.clone(),
                };
                let name = g.nom.clone();
                d = d.push(
                    self.focusable(
                        self.toggle(member)
                            .label(label)
                            .font(self.font)
                            .text_size(crate::ui::tokens::ts(13.0))
                            .on_toggle_maybe(
                                idle.then_some(move |v| wrap(Msg::Member(name.clone(), v))),
                            ),
                    ),
                );
            }
        }

        // Suppression.
        if editable && !u.courant {
            if s.confirm_delete {
                d = d.push(small(crate::tr!(
                    "Supprimer le compte {n} ? Ses fichiers peuvent rester dans {d}.",
                    n = u.identifiant.clone(),
                    d = u.dossier.display().to_string()
                )));
                d = d.push(
                    row![
                        btn(
                            "Garder ses fichiers",
                            idle.then(|| wrap(Msg::Delete(false))),
                            button::danger
                        ),
                        btn(
                            "Supprimer aussi ses fichiers",
                            idle.then(|| wrap(Msg::Delete(true))),
                            button::danger
                        ),
                        btn("Annuler", Some(wrap(Msg::DeleteCancel)), button::secondary),
                    ]
                    .spacing(10),
                );
            } else {
                d = d.push(btn(
                    "Supprimer le compte…",
                    idle.then(|| wrap(Msg::DeleteAsk)),
                    button::secondary,
                ));
            }
        }
        container(d)
            .padding(iced::Padding {
                top: 4.0,
                right: 0.0,
                bottom: 8.0,
                left: AVATAR + 12.0,
            })
            .width(Length::Fill)
            .into()
    }

    pub(in crate::ui) fn users_update(&mut self, m: Msg) -> Task<UiMsg> {
        let Some(p) = self.panel.as_mut() else {
            return Task::none();
        };
        let s = &mut p.users;
        let user = |s: &State| {
            s.selected
                .and_then(|id| s.etat.utilisateurs.iter().find(|u| u.uid == id))
                .cloned()
        };
        match m {
            Msg::Loaded(e, v) => {
                s.loaded = true;
                s.etat = *e;
                s.avatars = v;
                s.busy = false;
                // Le compte ouvert a disparu : refermé.
                if let Some(id) = s.selected
                    && !s.etat.utilisateurs.iter().any(|u| u.uid == id)
                {
                    s.selected = None;
                }
                if let Some(u) = user(s) {
                    s.name = u.nom.clone();
                }
                Task::none()
            }
            Msg::Select(uid) => {
                s.selected = Some(uid);
                s.confirm_delete = false;
                s.pw1.clear();
                s.pw2.clear();
                s.issue = None;
                s.name = user(s).map(|u| u.nom).unwrap_or_default();
                Task::none()
            }
            Msg::Close => {
                s.selected = None;
                s.pw1.clear();
                s.pw2.clear();
                Task::none()
            }
            Msg::Name(v) => {
                s.name = v;
                Task::none()
            }
            Msg::SaveName => {
                let Some(c) = user(s).and_then(|u| u.chemin) else {
                    return Task::none();
                };
                s.busy = true;
                run(crate::users::renommer(c, s.name.clone()), "Nom enregistré.")
            }
            Msg::PickAvatar => {
                let start = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Images"));
                Task::perform(
                    crate::portal::pick_image(
                        crate::i18n::tr("Avatar du compte").to_string(),
                        start,
                    ),
                    |p| wrap(Msg::AvatarPicked(p)),
                )
            }
            Msg::AvatarPicked(None) => Task::none(),
            Msg::AvatarPicked(Some(f)) => {
                let Some(u) = user(s) else {
                    return Task::none();
                };
                s.busy = true;
                run(crate::users::avatar(u.chemin, f), "Avatar enregistré.")
            }
            Msg::Admin(v) => {
                let Some(c) = user(s).and_then(|u| u.chemin) else {
                    return Task::none();
                };
                s.busy = true;
                run(crate::users::type_admin(c, v), "Type du compte changé.")
            }
            Msg::Locked(v) => {
                let Some(c) = user(s).and_then(|u| u.chemin) else {
                    return Task::none();
                };
                s.busy = true;
                run(
                    crate::users::verrouiller(c, v),
                    if v {
                        "Compte verrouillé."
                    } else {
                        "Compte déverrouillé."
                    },
                )
            }
            Msg::Pw1(v) => {
                s.pw1 = v;
                Task::none()
            }
            Msg::Pw2(v) => {
                s.pw2 = v;
                Task::none()
            }
            Msg::SavePw => {
                let Some(c) = user(s).and_then(|u| u.chemin) else {
                    return Task::none();
                };
                if pw_problem(&s.pw1, &s.pw2).is_some() {
                    return Task::none();
                }
                let clair = std::mem::take(&mut s.pw1);
                zeroize::Zeroize::zeroize(&mut s.pw2);
                s.busy = true;
                run(crate::users::mot_de_passe(c, clair), "Mot de passe changé.")
            }
            Msg::Member(g, add) => {
                let Some(u) = user(s) else {
                    return Task::none();
                };
                s.busy = true;
                run(
                    crate::users::membre(u.identifiant, g, add),
                    "Groupes changés : effet à la prochaine ouverture de session.",
                )
            }
            Msg::DeleteAsk | Msg::DeleteCancel => {
                s.confirm_delete = matches!(m, Msg::DeleteAsk);
                Task::none()
            }
            Msg::Delete(files) => {
                let Some(u) = user(s) else {
                    return Task::none();
                };
                s.confirm_delete = false;
                s.selected = None;
                s.busy = true;
                run(crate::users::supprimer(u.uid, files), "Compte supprimé.")
            }
            Msg::AddOpen(open) => {
                s.adding = open;
                s.new_name.clear();
                s.new_login.clear();
                s.new_login_edited = false;
                zeroize::Zeroize::zeroize(&mut s.new_pw1);
                zeroize::Zeroize::zeroize(&mut s.new_pw2);
                s.new_admin = false;
                Task::none()
            }
            Msg::NewName(v) => {
                if !s.new_login_edited {
                    s.new_login = crate::users::identifiant_proposé(&v);
                }
                s.new_name = v;
                Task::none()
            }
            Msg::NewLogin(v) => {
                s.new_login_edited = !v.is_empty();
                s.new_login = v;
                Task::none()
            }
            Msg::NewPw1(v) => {
                s.new_pw1 = v;
                Task::none()
            }
            Msg::NewPw2(v) => {
                s.new_pw2 = v;
                Task::none()
            }
            Msg::NewAdmin(v) => {
                s.new_admin = v;
                Task::none()
            }
            Msg::Create => {
                if pw_problem(&s.new_pw1, &s.new_pw2).is_some() {
                    return Task::none();
                }
                let (login, name, admin) = (s.new_login.clone(), s.new_name.clone(), s.new_admin);
                let clair = std::mem::take(&mut s.new_pw1);
                zeroize::Zeroize::zeroize(&mut s.new_pw2);
                s.busy = true;
                Task::perform(
                    async move {
                        let c = crate::users::créer(login, name.trim().to_string(), admin).await?;
                        crate::users::mot_de_passe(c.clone(), clair).await?;
                        Ok(c)
                    },
                    |r| wrap(Msg::Created(r)),
                )
            }
            Msg::Created(r) => {
                match r {
                    Ok(_) => {
                        s.adding = false;
                        s.issue = Some((
                            true,
                            crate::tr!("Compte {n} créé.", n = s.new_login.clone()),
                        ));
                        s.new_name.clear();
                        s.new_login.clear();
                    }
                    Err(e) => s.issue = Some((false, e)),
                }
                load()
            }
            Msg::GroupName(v) => {
                s.group_name = v.trim().to_string();
                Task::none()
            }
            Msg::CreateGroup => {
                let n = std::mem::take(&mut s.group_name);
                s.busy = true;
                run(crate::users::créer_groupe(n), "Groupe créé.")
            }
            Msg::DeleteGroupAsk(g) => {
                s.confirm_group = g;
                Task::none()
            }
            Msg::DeleteGroup(g) => {
                s.confirm_group = None;
                s.busy = true;
                run(crate::users::supprimer_groupe(g), "Groupe supprimé.")
            }
            Msg::Done(r, ok) => {
                s.issue = Some(match r {
                    Ok(()) => {
                        zeroize::Zeroize::zeroize(&mut s.pw1);
                        zeroize::Zeroize::zeroize(&mut s.pw2);
                        (true, crate::i18n::tr(ok).to_string())
                    }
                    Err(e) => (false, e),
                });
                load()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mot_de_passe_controle() {
        assert!(pw_problem("", "").is_some());
        assert!(pw_problem("court", "court").is_some());
        assert!(pw_problem("assez-long", "assez-lonG").is_some());
        assert_eq!(pw_problem("assez-long", "assez-long"), None);
    }

    #[test]
    fn derniere_connexion() {
        assert_eq!(last_login(None), None);
        assert!(
            last_login(Some(1_700_000_000))
                .unwrap()
                .starts_with("2023-11-1")
        );
    }
}
