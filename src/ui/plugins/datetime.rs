//! Paquet intégré « Date et heure » (MLG-18) : fuseau horaire et
//! synchronisation réseau de l'horloge. Le fuseau se lit dans `/etc/localtime` ;
//! le réglage passe par `org.freedesktop.timedate1` (systemd, ou
//! openrc-settingsd), et son autorisation par l'agent polkit de hyprdesk.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use crate::i18n::text;
use iced::widget::{button, column, pick_list, row};
use iced::{Alignment, Element, Length, Task};
use std::path::Path;

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::bus::{self, Activation, Bus, Cible};

pub const INFO: PluginInfo = PluginInfo {
    id: "datetime",
    label: "Date et heure",
    icon: "preferences-system-time",
    summary: "Fuseau horaire et mise à l'heure automatique par le réseau.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::DateTime(m)))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub timezone: String,
    pub ntp: bool,
    pub can_ntp: bool,
    pub synced: bool,
    pub local_rtc: bool,
    pub zones: Vec<String>,
    pub loaded: bool,
    /// `timedate1` répond : le fuseau se règle.
    pub can_set: bool,
    /// Dernière erreur du réglage (refus, annulation).
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(State),
    Zone(String),
    Ntp(bool),
}

const TIMEDATE: Cible<'static> = Cible {
    nom: "org.freedesktop.timedate1",
    chemin: "/org/freedesktop/timedate1",
    iface: "org.freedesktop.timedate1",
};
/// Le temps de taper son mot de passe.
const RÉGLAGE: std::time::Duration = std::time::Duration::from_secs(120);
const ZONEINFO: &str = "/usr/share/zoneinfo";

/// Fuseau d'un lien `/etc/localtime` (`../usr/share/zoneinfo/Europe/Paris`).
fn zone_of(link: &Path) -> Option<String> {
    let s = link.to_str()?;
    let (_, zone) = s.split_once("/zoneinfo/")?;
    let zone = zone
        .strip_prefix("posix/")
        .or_else(|| zone.strip_prefix("right/"))
        .unwrap_or(zone);
    (!zone.is_empty()).then(|| zone.to_string())
}

/// Fuseau du système : le lien `/etc/localtime`, sinon `/etc/timezone`
/// (Debian, Gentoo), sinon UTC.
fn timezone() -> String {
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|l| zone_of(&l))
        .or_else(|| {
            std::fs::read_to_string("/etc/timezone")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "UTC".into())
}

/// Fuseaux de `tzdata.zi` (lignes `Z nom …` et `L cible nom`), triés.
pub fn parse_zones(tzdata: &str) -> Vec<String> {
    let mut v: Vec<String> = tzdata
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            match w.next()? {
                "Z" => w.next(),
                "L" => w.nth(1),
                _ => None,
            }
        })
        .map(String::from)
        .chain(std::iter::once("UTC".into()))
        .collect();
    v.sort();
    v.dedup();
    v
}

fn property<T: TryFrom<zbus::zvariant::OwnedValue>>(name: &str) -> Option<T> {
    bus::propriété(Bus::Système, Activation::Permise, TIMEDATE, name)
}

/// Lit l'état (bloquant, court).
pub fn read() -> State {
    let mut s = State {
        loaded: true,
        timezone: timezone(),
        zones: std::fs::read_to_string(Path::new(ZONEINFO).join("tzdata.zi"))
            .map(|t| parse_zones(&t))
            .unwrap_or_default(),
        ..Default::default()
    };
    if let Some(z) = property::<String>("Timezone") {
        s.can_set = true;
        if !z.is_empty() {
            s.timezone = z;
        }
        s.ntp = property("NTP").unwrap_or_default();
        s.can_ntp = property("CanNTP").unwrap_or_default();
        s.synced = property("NTPSynchronized").unwrap_or_default();
        s.local_rtc = property("LocalRTC").unwrap_or_default();
    }
    s
}

pub fn load() -> Task<UiMsg> {
    Task::perform(
        async { tokio::task::spawn_blocking(read).await.unwrap_or_default() },
        |s| wrap(Msg::Loaded(s)),
    )
}

/// Un réglage hors du fil de l'interface (il attend l'agent polkit), puis
/// relecture.
fn run(set: impl FnOnce() -> Result<(), String> + Send + 'static) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let r = set();
                let mut s = read();
                s.error = r.err().filter(|e| !e.is_empty());
                s
            })
            .await
            .unwrap_or_default()
        },
        |s| wrap(Msg::Loaded(s)),
    )
}

/// `SetTimezone`, `SetNTP` : la valeur, et « demander l'autorisation ».
fn set<V>(method: &'static str, value: V) -> Result<(), String>
where
    V: serde::Serialize + zbus::zvariant::Type + Sync,
{
    bus::appeler_sous(
        RÉGLAGE,
        Bus::Système,
        Activation::Permise,
        TIMEDATE,
        method,
        &(value, true),
    )
}

impl App {
    pub(in crate::ui) fn datetime_page(&self) -> Element<'_, UiMsg> {
        let dim = self.ink().dim;
        let Some(s) = self
            .panel
            .as_ref()
            .map(|p| &p.datetime)
            .filter(|s| s.loaded)
        else {
            return text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(dim)
                .into();
        };
        let zone: Element<'_, UiMsg> = if s.can_set {
            self.choosable(
                pick_list(s.zones.clone(), Some(s.timezone.clone()), |z| {
                    wrap(Msg::Zone(z))
                })
                .font(self.font)
                .width(Length::Fixed(320.0)),
            )
        } else {
            text(s.timezone.clone())
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .into()
        };
        let mut col = column![
            self.section("Fuseau horaire"),
            self.field("Fuseau", "", zone),
            self.section("Horloge"),
        ]
        .spacing(10);
        if !s.can_set {
            col = col.push(
                text("Ce système ne laisse pas régler l'horloge d'ici : il y manque le service timedate1 (systemd, ou openrc-settingsd sous OpenRC).")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        } else if s.can_ntp {
            col = col.push(self.field(
                "Mise à l'heure automatique (réseau)",
                "",
                self.focusable(self.toggle(s.ntp).on_toggle(|v| wrap(Msg::Ntp(v)))),
            ));
            col = col.push(
                text(if s.synced {
                    "Horloge synchronisée."
                } else {
                    "Horloge pas encore synchronisée."
                })
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            );
        } else {
            col = col.push(
                text("Aucun service de synchronisation de l'horloge disponible.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        if s.local_rtc {
            col = col.push(
                text(
                    "L'horloge matérielle est à l'heure locale (double démarrage avec Windows ?).",
                )
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            );
        }
        if let Some(e) = &s.error {
            col = col.push(
                row![
                    text(e.clone())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(crate::ui::tone::warning())
                        .width(Length::Fill),
                    self.focusable(
                        button(
                            text("Relire")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([4, 10])
                        .on_press(UiMsg::Panel(PanelMsg::Tab(INFO.id)))
                    ),
                ]
                .align_y(Alignment::Center),
            );
        }
        col.into()
    }

    pub(in crate::ui) fn datetime_update(&mut self, m: Msg) -> Task<UiMsg> {
        match m {
            Msg::Loaded(s) => {
                if let Some(p) = self.panel.as_mut() {
                    p.datetime = s;
                }
                Task::none()
            }
            Msg::Zone(z) => run(move || set("SetTimezone", z)),
            Msg::Ntp(v) => run(move || set("SetNTP", v)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuseau_du_lien() {
        for l in [
            "/usr/share/zoneinfo/Europe/Paris",
            "../usr/share/zoneinfo/Europe/Paris",
            "/usr/share/zoneinfo/posix/Europe/Paris",
        ] {
            assert_eq!(zone_of(Path::new(l)).as_deref(), Some("Europe/Paris"));
        }
        assert_eq!(zone_of(Path::new("/etc/autre")), None);
    }

    #[test]
    fn liste_des_fuseaux() {
        let z = parse_zones(
            "# version 2026f\nR F 1916 o - Jun 14 23s 1 S\nZ Europe/Paris 0:9:21 - LMT 1891\n0:9:21 - PMT 1911\nL Europe/Paris Europe/Monaco\nZ Africa/Abidjan -0:16:8 - LMT 1912\n",
        );
        assert_eq!(
            z,
            ["Africa/Abidjan", "Europe/Monaco", "Europe/Paris", "UTC"]
        );
    }
}
