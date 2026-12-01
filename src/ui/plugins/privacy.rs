//! Paquet intégré « Confidentialité et sécurité » (MLG-484) : le volet des
//! Réglages Système de macOS. Ce que les applications peuvent demander, ce
//! que le bureau retient, et l'état de sécurité du poste.
//!
//! Aligné sur freedesktop (`crate::privacy`) : les permissions sont celles
//! du magasin des portails (`org.freedesktop.impl.portal.PermissionStore`),
//! retirables une à une ; caméra, micro et localisation se coupent pour
//! toutes les applications par le portail Lockdown ; les fichiers récents
//! sont la liste partagée de la spec Desktop Bookmark, la corbeille celle de
//! la spec Trash ; l'authentification d'administration passe par l'agent
//! polkit, les mots de passe des applications par le Secret Service.
//!
//! Le portail ne filtre que les applications qui lui demandent (MLG-485) :
//! « En ce moment » regarde les appareils eux-mêmes (`crate::media_use`), et
//! « Capture de l'écran » tient le contrôle des captures de Hyprland
//! (`ecosystem:enforce_permissions` et ses règles `permission`), sans lequel
//! tout programme de la session lit l'écran sans rien demander.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::widget::{button, column, pick_list, row, text};
use iced::{Alignment, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::fdo_services::Holder;
use crate::permission_store::{self as ps, Permission};
use crate::privacy::{Check, History, LOCKS, Security};

pub const INFO: PluginInfo = PluginInfo {
    id: "privacy",
    label: "Confidentialité et sécurité",
    icon: "hyprdesk-privacy",
    summary: "Permissions des applications, historique, verrouillage et sécurité du poste.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Privacy(m)))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub loaded: bool,
    /// Les permissions du magasin des portails.
    pub perms: Option<Result<Vec<Permission>, String>>,
    /// Verrous globaux : identifiant, les applications peuvent demander
    /// (`None` : clé illisible).
    pub locks: Vec<(&'static str, Option<bool>)>,
    pub history: History,
    pub security: Option<Security>,
    pub polkit: Option<Holder>,
    pub secrets: Option<Holder>,
    /// « Effacer » armé : le clic suivant vide la liste des fichiers récents.
    pub confirm_clear: bool,
    /// Qui se sert de la caméra, du micro ou de l'écran (relu toutes les 3 s
    /// tant que le volet est ouvert).
    pub in_use: Option<crate::media_use::InUse>,
    /// Contrôle des captures appliqué par Hyprland en ce moment (lu à son
    /// démarrage) ; `None` : illisible.
    pub capture_live: Option<bool>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Box<State>),
    PermsLoaded(Result<Vec<Permission>, String>),
    /// Permettre ou non aux applications de demander caméra, micro,
    /// localisation.
    Lock(&'static str, bool),
    Revoke(Permission),
    RememberRecent(bool),
    RecentAge(Days),
    ClearAsk,
    Clear,
    ClearCancel,
    TrashAuto(bool),
    TrashAge(Days),
    /// Un réglage GSettings écrit : relire.
    Written(Result<(), String>),
    /// Relevé des appareils en usage (toutes les 3 s, volet ouvert).
    Tick,
    InUse(crate::media_use::InUse),
    /// Les programmes demandent (ou non) avant de capturer l'écran.
    CaptureControl(bool),
}

/// Une durée en jours (-1 : toujours) et son libellé.
#[derive(Debug, Clone, PartialEq)]
pub struct Days(pub i64, pub String);

impl std::fmt::Display for Days {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

fn days_label(d: i64) -> String {
    match d {
        d if d < 0 => crate::i18n::tr("Toujours").to_string(),
        1 => crate::i18n::tr("1 jour").to_string(),
        d => crate::tr!("{n} jours", n = d),
    }
}

fn days_choices(values: &[i64], current: Option<i64>) -> (Vec<Days>, Option<Days>) {
    let mut v: Vec<i64> = values.to_vec();
    if let Some(c) = current
        && !v.contains(&c)
    {
        v.push(c);
        v.sort_by_key(|d| if *d < 0 { i64::MAX } else { *d });
    }
    let list: Vec<Days> = v.into_iter().map(|d| Days(d, days_label(d))).collect();
    let cur = current.and_then(|c| list.iter().find(|d| d.0 == c).cloned());
    (list, cur)
}

/// Les permissions groupées par entrée suivie, dans l'ordre de
/// `permission_store::SUIVIES` ; les autres (périphériques USB) à la fin.
pub fn grouped(perms: &[Permission]) -> Vec<(String, Vec<&Permission>)> {
    let mut out: Vec<(String, Vec<&Permission>)> = ps::SUIVIES
        .iter()
        .map(|(t, i, _)| {
            (
                ps::libellé(t, i),
                perms
                    .iter()
                    .filter(|p| p.table == *t && p.id == *i)
                    .collect(),
            )
        })
        .collect();
    let other: Vec<&Permission> = perms
        .iter()
        .filter(|p| {
            !ps::SUIVIES
                .iter()
                .any(|(t, i, _)| p.table == *t && p.id == *i)
        })
        .collect();
    if !other.is_empty() {
        out.push((crate::i18n::tr("Périphériques USB").to_string(), other));
    }
    out
}

/// Lit le magasin des permissions.
fn load_perms() -> Task<UiMsg> {
    Task::perform(ps::lire(), |r| wrap(Msg::PermsLoaded(r)))
}

/// Relève qui se sert de la caméra, du micro ou de l'écran, hors du fil de
/// l'interface.
fn load_in_use() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(crate::media_use::read)
                .await
                .unwrap_or_default()
        },
        |u| wrap(Msg::InUse(u)),
    )
}

/// De quoi remplir la page : GSettings, corbeille, disques et services,
/// lus hors du fil de l'interface.
pub fn load() -> Task<UiMsg> {
    let rest = Task::perform(
        async {
            let blocking = tokio::task::spawn_blocking(|| {
                let locks: Vec<(&'static str, Option<bool>)> =
                    LOCKS.iter().map(|l| (l.id, l.allowed())).collect();
                let polkit = match crate::takeover::polkit_holder() {
                    Some(other) => Holder::Other(other),
                    None => {
                        let name = super::super::polkit::component().name;
                        let ours = crate::session::snapshot()
                            .iter()
                            .any(|(d, s)| d.name == name && s.pid.is_some());
                        if ours {
                            Holder::Hyprdesk("hyprdesk-polkit".into())
                        } else {
                            Holder::Free
                        }
                    }
                };
                (
                    locks,
                    crate::privacy::history(),
                    crate::privacy::security(),
                    polkit,
                    crate::privacy::capture_control_live(),
                )
            })
            .await;
            let secrets = match zbus::Connection::session().await {
                Ok(c) => {
                    let dbus = zbus::fdo::DBusProxy::new(&c).await.ok();
                    crate::fdo_services::bus_holder(dbus.as_ref(), "org.freedesktop.secrets").await
                }
                Err(_) => Holder::Free,
            };
            let (locks, history, security, polkit, capture_live) = blocking.unwrap_or_else(|_| {
                (
                    Vec::new(),
                    History::default(),
                    Security {
                        disk: Check::Unknown,
                        firewall: Check::Unknown,
                        secure_boot: Check::Unknown,
                    },
                    Holder::Free,
                    None,
                )
            });
            State {
                loaded: true,
                perms: None,
                locks,
                history,
                security: Some(security),
                polkit: Some(polkit),
                secrets: Some(secrets),
                confirm_clear: false,
                in_use: None,
                capture_live,
            }
        },
        |s| wrap(Msg::Loaded(Box::new(s))),
    );
    Task::batch([rest, load_perms(), load_in_use()])
}

/// Relit l'historique et les verrous après une écriture.
fn reload_history() -> Task<UiMsg> {
    load()
}

/// Écrit une clé GSettings hors du fil de l'interface, puis relit.
fn write(schema: &'static str, key: &'static str, value: String) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || crate::gsettings::set(schema, key, &value))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        },
        |r| wrap(Msg::Written(r)),
    )
}

/// Le texte d'un point de sécurité, et s'il est en place.
fn check_line(c: &Check, on: &str, off: &str) -> (String, Option<bool>) {
    match c {
        Check::On(by) => (
            crate::tr!("{s} ({by})", s = crate::i18n::tr(on), by = by.clone()),
            Some(true),
        ),
        Check::Off => (crate::i18n::tr(off).to_string(), Some(false)),
        Check::Unknown => (crate::i18n::tr("inconnu").to_string(), None),
    }
}

fn holder_line(h: &Holder) -> (String, Option<bool>) {
    match h {
        Holder::Hyprdesk(by) => (crate::tr!("hyprdesk ({by})", by = by.clone()), Some(true)),
        Holder::Other(by) => (by.clone(), Some(true)),
        Holder::Free => (crate::i18n::tr("personne").to_string(), Some(false)),
    }
}

/// Octets lisibles : « 12,3 Mo ».
fn bytes(b: u64) -> String {
    let units = ["o", "Ko", "Mo", "Go", "To"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1000.0 && i + 1 < units.len() {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} o")
    } else {
        format!("{v:.1} {}", units[i]).replace('.', ",")
    }
}

/// Les noms des programmes d'une liste, séparés par des virgules.
fn names(list: &[crate::media_use::User], apps: &[crate::launch::AppInfo]) -> String {
    let mut v: Vec<String> = Vec::new();
    for u in list {
        let n = crate::media_use::display_name(u, apps);
        if !v.contains(&n) {
            v.push(n);
        }
    }
    v.join(", ")
}

impl App {
    pub(in crate::ui) fn privacy_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let Some(s) = self.panel.as_ref().map(|p| &p.privacy).filter(|s| s.loaded) else {
            return crate::i18n::text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.dim)
                .into();
        };
        let small = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let tr = |t: &str| crate::i18n::tr(t).to_string();
        let line = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.fg)
                .width(Length::Fill)
        };
        let mut col = column![small(tr(
            "Les applications isolées (Flatpak) demandent la caméra, le micro, la position ou une capture d'écran par les portails (xdg-desktop-portal) ; la réponse est rangée dans le magasin des permissions. Une application installée par le système peut ouvrir la caméra et le micro sans demander : « En ce moment » montre qui s'en sert, portail ou non."
        ))]
        .spacing(10);

        // En ce moment : les appareils eux-mêmes, pas le portail.
        col = col.push(self.section("En ce moment"));
        let accent = ink.accent;
        let none = Vec::new();
        let u = s.in_use.as_ref();
        let cam = u.map(|u| &u.camera).unwrap_or(&none);
        let mic = u.map(|u| &u.microphone).unwrap_or(&none);
        let scr = u.map(|u| &u.screen).unwrap_or(&none);
        let screen_text = if !scr.is_empty() {
            Some(names(scr, &self.apps))
        } else if self.toasts.share_on {
            Some(tr("partagé (application inconnue)"))
        } else {
            None
        };
        let rows_now: [(&'static str, Option<String>); 3] = [
            ("Caméra", (!cam.is_empty()).then(|| names(cam, &self.apps))),
            ("Micro", (!mic.is_empty()).then(|| names(mic, &self.apps))),
            ("Écran", screen_text),
        ];
        for (label, who) in rows_now {
            let on = who.is_some();
            let (mark, color) = if on {
                ("●", accent)
            } else {
                ("○", ink.dim)
            };
            let value = match (who, u) {
                (Some(w), _) => w,
                (None, Some(_)) => tr("personne"),
                (None, None) => tr("relevé…"),
            };
            col = col.push(
                row![
                    text(mark)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(color)
                        .width(Length::Fixed(16.0)),
                    crate::i18n::text(label)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(ink.fg)
                        .width(Length::FillPortion(2)),
                    text(value)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(if on { ink.fg } else { ink.dim })
                        .width(Length::FillPortion(3)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        col = col.push(small(tr(
            "Relevé sur les appareils (PipeWire, /dev/video, ALSA) toutes les 3 secondes ; la barre a le même témoin (modules Caméra et micro, Partage d'écran). Une capture par les protocoles de Hyprland ne se voit pas ici : voir Capture de l'écran.",
        )));

        // Permissions, par type.
        col = col.push(self.section("Permissions des applications"));
        match &s.perms {
            None => col = col.push(small(tr("Relevé des permissions…"))),
            Some(Err(e)) => {
                col = col.push(
                    text(format!("✗ {e}"))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(crate::ui::tone::warning()),
                )
            }
            Some(Ok(perms)) => {
                for (i, (label, list)) in grouped(perms).into_iter().enumerate() {
                    let mut group = column![
                        text(label)
                            .font(self.title_font())
                            .size(crate::ui::tokens::ts(13.0))
                            .color(ink.fg)
                    ]
                    .spacing(6);
                    // Le verrou global de ce type, s'il en a un.
                    let lock = ps::SUIVIES
                        .get(i)
                        .and_then(|(_, id, _)| LOCKS.iter().find(|l| l.id == *id));
                    if let Some(l) = lock {
                        let allowed = s.locks.iter().find(|(id, _)| *id == l.id).and_then(|x| x.1);
                        match allowed {
                            Some(on) => {
                                let id = l.id;
                                group = group.push(
                                    self.focusable(
                                        self.toggle(on)
                                            .label(crate::i18n::tr(
                                                "Les applications peuvent le demander",
                                            ))
                                            .font(self.font)
                                            .text_size(crate::ui::tokens::ts(13.0))
                                            .on_toggle(move |v| wrap(Msg::Lock(id, v))),
                                    ),
                                );
                                if !on {
                                    group = group.push(small(tr(
                                        "Coupé : le portail refuse sans demander (Lockdown), pour toutes les applications qui passent par lui.",
                                    )));
                                }
                            }
                            None => {
                                group = group.push(small(tr(
                                    "Réglage global indisponible (gsettings ou schéma GNOME absent).",
                                )));
                            }
                        }
                    }
                    if list.is_empty() {
                        group =
                            group.push(small(tr("Aucune application n'a demandé par le portail.")));
                    }
                    for p in list {
                        let name = if p.app.is_empty() {
                            tr("Applications sans identifiant")
                        } else {
                            crate::portal_access::nom_de_l_application(&p.app, &self.apps)
                        };
                        let label = if p.table == crate::portal_usb::TABLE_RETENUE {
                            crate::tr!("{a} — {quoi}", a = name, quoi = ps::libellé_de(p))
                        } else {
                            crate::tr!(
                                "{a} : {etat}",
                                a = name,
                                etat = ps::texte_état(&ps::état(p))
                            )
                        };
                        group = group.push(
                            row![
                                line(label),
                                self.focusable(
                                    button(
                                        crate::i18n::text("Retirer")
                                            .font(self.font)
                                            .size(crate::ui::tokens::ts(12.0)),
                                    )
                                    .padding([4, 10])
                                    .style(button::secondary)
                                    .on_press(wrap(Msg::Revoke(p.clone()))),
                                ),
                            ]
                            .spacing(10)
                            .align_y(Alignment::Center),
                        );
                    }
                    col = col.push(group);
                }
            }
        }

        col = col.push(small(tr(
            "Ces réponses et ces interrupteurs valent pour les applications isolées (Flatpak, Snap), obligées de passer par le portail, et pour celles qui le choisissent. Une application installée par le système (Brave, Chromium, Zoom…) ouvre la caméra et le micro directement : elle ne demande qu'à sa façon, dans ses propres réglages.",
        )));

        // Capture de l'écran : le contrôle de Hyprland.
        col = col.push(self.section("Capture de l'écran"));
        let hy = self
            .settings
            .hypr
            .as_ref()
            .unwrap_or(&self.cfg.general.hypr);
        let enforced = matches!(
            hy.options.get("ecosystem.enforce_permissions"),
            Some(crate::tiling::OptValue::Bool(true))
        );
        col = col.push(
            self.field(
                "Les programmes demandent avant de capturer l'écran",
                "",
                self.focusable(
                    self.toggle(enforced)
                        .on_toggle(|v| wrap(Msg::CaptureControl(v))),
                ),
            ),
        );
        if let Some(live) = s.capture_live
            && live != enforced
        {
            col = col.push(
                text(tr(if enforced {
                    "Allumé à la prochaine ouverture de session : Hyprland ne relit ce contrôle qu'à son démarrage."
                } else {
                    "Coupé à la prochaine ouverture de session : Hyprland ne relit ce contrôle qu'à son démarrage."
                }))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(crate::ui::tone::warning())
                .width(Length::Fill),
            );
        }
        if enforced {
            use super::super::hyprset::{Msg as H, wrap as hs};
            let modes: Vec<String> = crate::hyprset::PERMISSION_MODES
                .iter()
                .map(|(_, l)| tr(l))
                .collect();
            let mut any = false;
            for (i, perm) in hy.permissions.iter().enumerate() {
                if perm.kind != "screencopy" {
                    continue;
                }
                any = true;
                let current = crate::hyprset::PERMISSION_MODES
                    .iter()
                    .find(|(k, _)| *k == perm.mode)
                    .map(|(_, l)| tr(l));
                let (pm, ms) = (perm.clone(), modes.clone());
                col = col.push(
                    row![
                        column![
                            line(crate::privacy::rule_program(&perm.target)),
                            small(perm.target.clone()),
                        ]
                        .width(Length::Fill),
                        self.choosable(
                            pick_list(modes.clone(), current, move |l: String| {
                                let j = ms.iter().position(|o| *o == l).unwrap_or(0);
                                hs(H::Perm(
                                    i,
                                    Some(crate::hyprset::Permission {
                                        mode: crate::hyprset::PERMISSION_MODES[j].0.into(),
                                        ..pm.clone()
                                    }),
                                    true,
                                ))
                            })
                            .font(self.font)
                            .width(Length::Fixed(140.0)),
                        ),
                        self.focusable(
                            button(
                                crate::i18n::text("Retirer")
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0)),
                            )
                            .padding([4, 10])
                            .style(button::secondary)
                            .on_press(hs(H::Perm(i, None, true))),
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
            }
            if !any {
                col = col.push(small(tr(
                    "Aucun programme autorisé : les captures, le partage d'écran et l'Exposé demanderont à chaque fois.",
                )));
            }
            let missing = crate::hyprset::missing_presets(&hy.permissions).len();
            if missing > 0 {
                col = col.push(
                    self.focusable(
                        button(
                            text(crate::tr!(
                                "Ajouter les permissions conseillées ({n})",
                                n = missing
                            ))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 12])
                        .style(button::secondary)
                        .on_press(hs(H::PermPresets)),
                    ),
                );
            }
        }
        col = col.push(small(tr(
            "Sans ce contrôle, tout programme lancé dans la session peut lire l'écran par les protocoles de capture de Hyprland, sans rien demander. Allumé, Hyprland demande pour chaque programme qui n'est pas autorisé ici ; grim, le portail, hyprpicker, wf-recorder et hyprdesk le sont d'office. Le partage d'écran des applications passe, lui, par le portail : hyprdesk demande quoi montrer à chaque fois.",
        )));

        // Historique : fichiers récents et corbeille.
        col = col.push(self.section("Historique"));
        let h = &s.history;
        match h.remember_recent {
            Some(on) => {
                col = col.push(self.field(
                    "Retenir les fichiers récents",
                    "",
                    self.focusable(
                        self.toggle(on)
                            .on_toggle(|v| wrap(Msg::RememberRecent(v))),
                    ),
                ));
                if on {
                    let (list, cur) = days_choices(&[1, 7, 30, -1], h.recent_max_age);
                    col = col.push(self.field(
                        "Garder pendant",
                        "",
                        self.choosable(
                            pick_list(list, cur, |d| wrap(Msg::RecentAge(d)))
                                .font(self.font)
                                .width(Length::Fixed(200.0)),
                        ),
                    ));
                }
            }
            None => col = col.push(small(tr(
                "Réglages GSettings indisponibles : gsettings ou le schéma org.gnome.desktop.privacy manque.",
            ))),
        }
        let count = match h.recent_count {
            0 => tr("La liste des fichiers récents est vide."),
            1 => tr("1 fichier dans la liste des fichiers récents."),
            n => crate::tr!("{n} fichiers dans la liste des fichiers récents.", n = n),
        };
        let mut clear = row![small(count)].spacing(10).align_y(Alignment::Center);
        if h.recent_count > 0 {
            if s.confirm_clear {
                clear = clear
                    .push(
                        self.focusable(
                            button(
                                crate::i18n::text("Effacer vraiment")
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0)),
                            )
                            .padding([4, 10])
                            .style(button::danger)
                            .on_press(wrap(Msg::Clear)),
                        ),
                    )
                    .push(
                        self.focusable(
                            button(
                                crate::i18n::text("Annuler")
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0)),
                            )
                            .padding([4, 10])
                            .style(button::secondary)
                            .on_press(wrap(Msg::ClearCancel)),
                        ),
                    );
            } else {
                clear = clear.push(
                    self.focusable(
                        button(
                            crate::i18n::text("Effacer l'historique")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::ClearAsk)),
                    ),
                );
            }
        }
        col = col.push(clear);
        col = col.push(small(tr(
            "La liste est partagée par les applications (recently-used.xbel, spec Desktop Bookmark) : le dialogue de fichiers, les éditeurs et les visionneuses y puisent.",
        )));
        if let Some(on) = h.trash_auto {
            col = col.push(self.field(
                "Vider la corbeille automatiquement",
                "",
                self.focusable(self.toggle(on).on_toggle(|v| wrap(Msg::TrashAuto(v)))),
            ));
            if on {
                let (list, cur) = days_choices(&[1, 7, 14, 30], h.trash_age);
                col = col.push(
                    self.field(
                        "Après",
                        "",
                        self.choosable(
                            pick_list(list, cur, |d| wrap(Msg::TrashAge(d)))
                                .font(self.font)
                                .width(Length::Fixed(200.0)),
                        ),
                    ),
                );
            }
        }
        let trash = match h.trash_items {
            0 => tr("La corbeille est vide."),
            n => crate::tr!(
                "Corbeille : {n} élément(s), {taille}.",
                n = n,
                taille = bytes(h.trash_bytes)
            ),
        };
        col = col.push(small(trash));
        col = col.push(small(tr(
            "Les éléments mis à la corbeille depuis plus longtemps que la durée choisie sont supprimés par hyprdesk, une fois par heure (spec Trash, date de mise à la corbeille).",
        )));

        // Sécurité.
        col = col.push(self.section("Sécurité"));
        let mut rows: Vec<(&'static str, String, Option<bool>)> = Vec::new();
        let idle = crate::idle::effective(&self.cfg.general.idle);
        let lock = if !idle.manage {
            (tr("réglé hors de hyprdesk (hypridle)"), None)
        } else if idle.lock == 0 {
            (tr("jamais sur inactivité"), Some(false))
        } else {
            (
                crate::tr!("après {n} min d'inactivité", n = idle.lock.div_ceil(60)),
                Some(true),
            )
        };
        rows.push(("Verrouillage de la session", lock.0, lock.1));
        if let Some(h) = &s.polkit {
            let (t, ok) = holder_line(h);
            rows.push(("Authentification d'administration (polkit)", t, ok));
        }
        if let Some(h) = &s.secrets {
            let (t, ok) = holder_line(h);
            rows.push(("Mots de passe des applications (Secret Service)", t, ok));
        }
        if let Some(sec) = &s.security {
            let (t, ok) = check_line(&sec.disk, "chiffré", "non chiffré");
            rows.push(("Disque système", t, ok));
            let (t, ok) = check_line(&sec.firewall, "actif", "aucun actif");
            rows.push(("Pare-feu", t, ok));
            let (t, ok) = check_line(&sec.secure_boot, "actif", "coupé");
            rows.push(("Démarrage sécurisé (Secure Boot)", t, ok));
        }
        for (label, value, ok) in rows {
            let (mark, color) = match ok {
                Some(true) => ("✓", ink.fg),
                Some(false) => ("!", crate::ui::tone::warning()),
                None => ("·", ink.dim),
            };
            col = col.push(
                row![
                    text(mark)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(color)
                        .width(Length::Fixed(16.0)),
                    crate::i18n::text(label)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(ink.fg)
                        .width(Length::FillPortion(3)),
                    text(value)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(color)
                        .width(Length::FillPortion(2)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        let pol = crate::policy::get();
        if *pol != crate::policy::Policy::default() {
            col = col.push(small(tr(
                "Ce poste est administré : /etc/hyprdesk/policy.toml impose certains réglages (verrouillage, empreinte, presse-papiers, plugins).",
            )));
        }
        col = col.push(
            row![
                small(tr(
                    "Délais, écran de verrouillage et empreinte : Verrouillage."
                )),
                self.focusable(
                    button(
                        crate::i18n::text("Ouvrir")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 12])
                    .style(button::secondary)
                    .on_press(UiMsg::Panel(PanelMsg::Tab("lock"))),
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        col.into()
    }

    pub(in crate::ui) fn privacy_update(&mut self, m: Msg) -> Task<UiMsg> {
        use crate::privacy::PRIVACY;
        match m {
            Msg::Loaded(mut s) => {
                if let Some(p) = self.panel.as_mut() {
                    // Les permissions et le relevé des appareils arrivent à
                    // part : gardés.
                    s.perms = p.privacy.perms.take();
                    s.in_use = p.privacy.in_use.take();
                    p.privacy = *s;
                }
                Task::none()
            }
            Msg::Tick => load_in_use(),
            Msg::InUse(u) => {
                if let Some(p) = self.panel.as_mut() {
                    p.privacy.in_use = Some(u);
                }
                Task::none()
            }
            Msg::CaptureControl(on) => {
                self.edit_hypr(|h| {
                    h.options.insert(
                        "ecosystem.enforce_permissions".into(),
                        crate::tiling::OptValue::Bool(on),
                    );
                    // Allumé : les programmes du bureau gardent leurs captures.
                    if on {
                        let add = crate::hyprset::missing_presets(&h.permissions);
                        h.permissions.extend(add);
                    }
                });
                self.commit()
            }
            Msg::PermsLoaded(r) => {
                if let Some(p) = self.panel.as_mut() {
                    p.privacy.perms = Some(r);
                }
                Task::none()
            }
            Msg::Lock(id, allowed) => {
                let Some(l) = crate::privacy::lock(id) else {
                    return Task::none();
                };
                write(l.schema, l.key, (allowed != l.inverted).to_string())
            }
            Msg::Revoke(perm) => Task::perform(
                async move {
                    let r = ps::retirer(&perm).await;
                    if let Err(e) = &r {
                        tracing::warn!("{}", crate::tr!("permission non retirée : {e}", e = e));
                    }
                },
                |_| UiMsg::Noop,
            )
            .chain(load_perms()),
            Msg::RememberRecent(v) => write(PRIVACY, "remember-recent-files", v.to_string()),
            Msg::RecentAge(d) => write(PRIVACY, "recent-files-max-age", d.0.to_string()),
            Msg::TrashAuto(v) => write(PRIVACY, "remove-old-trash-files", v.to_string()),
            Msg::TrashAge(d) => write(PRIVACY, "old-files-age", d.0.max(1).to_string()),
            Msg::ClearAsk | Msg::ClearCancel => {
                if let Some(p) = self.panel.as_mut() {
                    p.privacy.confirm_clear = matches!(m, Msg::ClearAsk);
                }
                Task::none()
            }
            Msg::Clear => {
                if let Some(p) = self.panel.as_mut() {
                    p.privacy.confirm_clear = false;
                }
                Task::perform(
                    async {
                        tokio::task::spawn_blocking(crate::privacy::clear_recent)
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| wrap(Msg::Written(r)),
                )
            }
            Msg::Written(r) => {
                if let Err(e) = r {
                    tracing::warn!("{}", crate::tr!("confidentialité : {e}", e = e));
                    crate::hypr::notify(3, 5000, &format!("hyprdesk : {e}"));
                }
                reload_history()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perm(table: &str, id: &str, app: &str) -> Permission {
        Permission {
            table: table.into(),
            id: id.into(),
            app: app.into(),
            valeurs: vec!["yes".into()],
        }
    }

    #[test]
    fn groupes_dans_l_ordre_des_entrees() {
        let v = vec![
            perm("location", "location", "org.gnome.Maps"),
            perm("devices", "camera", "org.mozilla.firefox"),
            perm(crate::portal_usb::TABLE_RETENUE, "1234:5678", "x"),
        ];
        let g = grouped(&v);
        assert_eq!(g.len(), ps::SUIVIES.len() + 1);
        assert_eq!(g[0].1.len(), 1, "caméra");
        assert_eq!(g[1].1.len(), 0, "micro");
        assert_eq!(g[2].1.len(), 1, "localisation");
        assert_eq!(g.last().unwrap().1.len(), 1, "USB à la fin");
        // Les verrous suivent l'ordre des trois premières entrées.
        for (i, l) in LOCKS.iter().enumerate() {
            assert_eq!(ps::SUIVIES[i].1, l.id);
        }
    }

    #[test]
    fn durees() {
        let (l, c) = days_choices(&[1, 7, 30, -1], Some(30));
        assert_eq!(l.len(), 4);
        assert_eq!(c.unwrap().0, 30);
        // Une valeur posée ailleurs reste choisie.
        let (l, c) = days_choices(&[1, 7, 30, -1], Some(90));
        assert_eq!(
            l.iter().map(|d| d.0).collect::<Vec<_>>(),
            [1, 7, 30, 90, -1]
        );
        assert_eq!(c.unwrap().0, 90);
        assert_eq!(bytes(999), "999 o");
        assert_eq!(bytes(12_300_000), "12,3 Mo");
    }
}
