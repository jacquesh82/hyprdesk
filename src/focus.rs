//! Modes Concentration (MLG-479) : des « Ne pas déranger » nommés. Chacun
//! laisse passer les notifications de ses applications autorisées et peut
//! s'allumer à heures fixes. Le mode `dnd` est le Silence du centre de
//! notifications : aucune application autorisée d'office, toujours là.
//!
//! L'état allumé reste celui du Silence (`notifications::Silence`, fichier
//! `dnd`) : il porte en plus le mode en service (`mode=`). Les modes eux-mêmes
//! sont gardés dans `~/.local/state/hyprdesk/concentration` :
//!
//! ```text
//! [travail]
//! name=Travail
//! allow=org.gnome.Calendar
//! schedule=1 09:00-18:00 1111100
//! ```
//!
//! `schedule` : allumée (`1`) ou non, heures de début et de fin (la fin peut
//! tomber le lendemain), jours du lundi au dimanche. Avant les modes,
//! `share=<mode>` : le mode qui s'allume pendant un partage d'écran (absent :
//! aucun).

use chrono::{DateTime, Datelike, Local, NaiveDate};

/// Le mode du Silence ordinaire : « Ne pas déranger ».
pub const DND: &str = "dnd";

/// Les modes livrés : ils ne se suppriment pas et gardent leur nom par défaut
/// tant qu'on ne leur en donne pas un autre.
const BUILTIN: &[(&str, &str)] = &[
    (DND, "Ne pas déranger"),
    ("travail", "Travail"),
    ("nuit", "Nuit"),
];

/// Fichier des modes.
pub fn path() -> std::path::PathBuf {
    crate::layout::state_dir().join("concentration")
}

/// Plage horaire d'un mode : de `start` à `end` (minutes depuis minuit ; une
/// fin avant le début tombe le lendemain), les jours de `days` (bit 0 : lundi,
/// bit 6 : dimanche).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Schedule {
    pub on: bool,
    pub start: u16,
    pub end: u16,
    pub days: u8,
}

/// Tous les jours.
pub const EVERY_DAY: u8 = 0b111_1111;
/// Du lundi au vendredi.
pub const WEEKDAYS: u8 = 0b001_1111;
/// Samedi et dimanche.
pub const WEEKEND: u8 = 0b110_0000;

impl Default for Schedule {
    fn default() -> Self {
        Self {
            on: false,
            start: 22 * 60,
            end: 7 * 60,
            days: EVERY_DAY,
        }
    }
}

/// « 09:05 ».
pub fn hhmm(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// « 09:05 » en minutes depuis minuit.
pub fn parse_hhmm(s: &str) -> Option<u16> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// L'instant local du jour `day` à `minutes` ; `None` dans un trou du
/// changement d'heure.
fn at(day: NaiveDate, minutes: u16) -> Option<i64> {
    day.and_hms_opt(u32::from(minutes / 60), u32::from(minutes % 60), 0)?
        .and_local_timezone(Local)
        .earliest()
        .map(|t| t.timestamp())
}

impl Schedule {
    /// La plage en cours à `now`, (début, fin) en secondes depuis l'époque :
    /// celle commencée aujourd'hui, ou hier quand elle passe minuit.
    pub fn window(&self, now: DateTime<Local>) -> Option<(i64, i64)> {
        if !self.on || self.start == self.end || self.days & EVERY_DAY == 0 {
            return None;
        }
        let t = now.timestamp();
        let today = now.date_naive();
        for day in [today, today.pred_opt()?] {
            if self.days & (1 << day.weekday().num_days_from_monday()) == 0 {
                continue;
            }
            let start = at(day, self.start)?;
            let end_day = if self.end > self.start {
                day
            } else {
                day.succ_opt()?
            };
            let end = at(end_day, self.end)?;
            if start <= t && t < end {
                return Some((start, end));
            }
        }
        None
    }

    /// « 22:00–07:00, tous les jours ».
    pub fn summary(&self) -> String {
        format!(
            "{}–{}, {}",
            hhmm(self.start),
            hhmm(self.end),
            days_label(self.days)
        )
    }

    fn render(&self) -> String {
        let days: String = (0..7)
            .map(|d| if self.days & (1 << d) != 0 { '1' } else { '0' })
            .collect();
        format!(
            "{} {}-{} {days}",
            u8::from(self.on),
            hhmm(self.start),
            hhmm(self.end)
        )
    }

    fn parse(s: &str) -> Option<Self> {
        let mut it = s.split_whitespace();
        let on = match it.next()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let (start, end) = it.next()?.split_once('-')?;
        let days = it.next()?;
        if days.len() != 7 {
            return None;
        }
        let mut mask = 0;
        for (i, c) in days.chars().enumerate() {
            match c {
                '1' => mask |= 1 << i,
                '0' => {}
                _ => return None,
            }
        }
        Some(Self {
            on,
            start: parse_hhmm(start)?,
            end: parse_hhmm(end)?,
            days: mask,
        })
    }
}

/// Les noms courts des jours, du lundi au dimanche.
pub const DAY_SHORT: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];

/// Les jours en toutes lettres : « tous les jours », « du lundi au
/// vendredi », « le week-end », sinon leurs noms courts.
pub fn days_label(days: u8) -> String {
    match days & EVERY_DAY {
        EVERY_DAY => crate::i18n::tr("tous les jours").to_string(),
        WEEKDAYS => crate::i18n::tr("du lundi au vendredi").to_string(),
        WEEKEND => crate::i18n::tr("le week-end").to_string(),
        0 => crate::i18n::tr("aucun jour").to_string(),
        d => (0..7)
            .filter(|i| d & (1 << i) != 0)
            .map(|i| crate::i18n::tr(DAY_SHORT[i]))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Un mode Concentration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    pub id: String,
    /// Nom donné ; vide : le nom par défaut d'un mode livré.
    pub name: String,
    /// Applications dont les notifications passent (clés de
    /// `toasts::passage_key`).
    pub allowed: Vec<String>,
    pub schedule: Schedule,
}

impl Mode {
    fn new(id: &str) -> Self {
        let schedule = match id {
            "travail" => Schedule {
                start: 9 * 60,
                end: 18 * 60,
                days: WEEKDAYS,
                ..Schedule::default()
            },
            _ => Schedule::default(),
        };
        Self {
            id: id.to_string(),
            name: String::new(),
            allowed: Vec::new(),
            schedule,
        }
    }

    /// Mode livré : ni supprimé ni sans nom.
    pub fn builtin(&self) -> bool {
        BUILTIN.iter().any(|(id, _)| *id == self.id)
    }

    /// Le nom affiché : le sien, sinon celui par défaut (traduit), sinon
    /// l'identifiant.
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_string();
        }
        BUILTIN
            .iter()
            .find(|(id, _)| *id == self.id)
            .map(|(_, l)| crate::i18n::tr(l).to_string())
            .unwrap_or_else(|| self.id.clone())
    }

    pub fn allows(&self, key: &str) -> bool {
        self.allowed.iter().any(|k| k == key)
    }
}

/// Les modes, dans l'ordre de la page ; `dnd` toujours en tête.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modes {
    pub list: Vec<Mode>,
    /// Le mode qui s'allume pendant un partage d'écran ; `None` : aucun.
    pub share: Option<String>,
}

impl Default for Modes {
    /// Les modes livrés, sans programmation allumée.
    fn default() -> Self {
        Self {
            list: BUILTIN.iter().map(|(id, _)| Mode::new(id)).collect(),
            share: None,
        }
    }
}

/// Un identifiant de mode : minuscules, chiffres et tirets.
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl Modes {
    /// Relit le fichier gardé ; les modes livrés sans lui.
    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .map(|t| Self::read(&t))
            .unwrap_or_default()
    }

    /// Lit le contenu du fichier ; `dnd` est remis en tête s'il manque.
    pub fn read(text: &str) -> Self {
        let mut list: Vec<Mode> = Vec::new();
        let mut share = None;
        for line in text.lines().map(str::trim) {
            if let Some(id) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let id = id.trim();
                if valid_id(id) && !list.iter().any(|m| m.id == id) {
                    list.push(Mode::new(id));
                }
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let Some(m) = list.last_mut() else {
                // Avant les modes : les réglages de l'ensemble.
                if k.trim() == "share" && valid_id(v.trim()) {
                    share = Some(v.trim().to_string());
                }
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "name" => m.name = v.to_string(),
                "allow" if !v.is_empty() && !m.allows(v) => m.allowed.push(v.to_string()),
                "schedule" => {
                    if let Some(s) = Schedule::parse(v) {
                        m.schedule = s;
                    }
                }
                _ => {}
            }
        }
        if !list.iter().any(|m| m.id == DND) {
            list.insert(0, Mode::new(DND));
        }
        // Un mode du partage qui n'existe plus : aucun.
        let share = share.filter(|id| list.iter().any(|m| m.id == *id));
        Self { list, share }
    }

    /// Le contenu du fichier gardé.
    pub fn render(&self) -> String {
        let mut out = String::new();
        if let Some(id) = &self.share {
            out.push_str(&format!("share={id}\n"));
        }
        for m in &self.list {
            out.push_str(&format!("[{}]\n", m.id));
            let name = m.name.replace(['\n', '\r'], " ");
            if !name.trim().is_empty() {
                out.push_str(&format!("name={}\n", name.trim()));
            }
            for k in &m.allowed {
                out.push_str(&format!("allow={k}\n"));
            }
            out.push_str(&format!("schedule={}\n", m.schedule.render()));
        }
        out
    }

    pub fn save(&self) {
        let p = path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&p, self.render());
    }

    pub fn get(&self, id: &str) -> Option<&Mode> {
        self.list.iter().find(|m| m.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Mode> {
        self.list.iter_mut().find(|m| m.id == id)
    }

    /// Le mode désigné par son identifiant ou son nom affiché, sans casse.
    pub fn find(&self, word: &str) -> Option<&Mode> {
        let w = word.trim().to_lowercase();
        self.list
            .iter()
            .find(|m| m.id == w)
            .or_else(|| self.list.iter().find(|m| m.label().to_lowercase() == w))
    }

    /// Le mode `id` laisse passer l'application `key`.
    pub fn allows(&self, id: &str, key: &str) -> bool {
        self.get(id).is_some_and(|m| m.allows(key))
    }

    /// Ajoute un mode, sans nom ni application : son identifiant.
    pub fn add(&mut self) -> String {
        let id = (1..)
            .map(|n| format!("mode-{n}"))
            .find(|id| self.get(id).is_none())
            .unwrap_or_default();
        self.list.push(Mode::new(&id));
        id
    }

    /// Retire un mode ajouté ; un mode livré reste.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.list.len();
        self.list.retain(|m| m.id != id || m.builtin());
        if self.share.as_deref() == Some(id) && self.get(id).is_none() {
            self.share = None;
        }
        self.list.len() != before
    }

    /// Le mode dont la plage programmée vient de commencer à `now` : (mode,
    /// début, fin) — une plage déjà appliquée (`applied` : mode et début) ne
    /// revient pas, coupée à la main ou non.
    pub fn due(
        &self,
        now: DateTime<Local>,
        applied: &[(String, i64)],
    ) -> Option<(String, i64, i64)> {
        self.list.iter().find_map(|m| {
            let (start, end) = m.schedule.window(now)?;
            (!applied.iter().any(|(id, s)| *id == m.id && *s == start))
                .then(|| (m.id.clone(), start, end))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn local(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .earliest()
            .unwrap()
    }

    #[test]
    fn les_modes_livres_et_le_fichier() {
        let m = Modes::default();
        let ids: Vec<&str> = m.list.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, [DND, "travail", "nuit"]);
        assert!(
            m.list.iter().all(|m| !m.schedule.on),
            "rien de programmé d'office"
        );
        assert_eq!(Modes::read(&m.render()), m, "aller-retour");

        let mut m = Modes::read(
            "[travail]\nname=Bureau\nallow=kitty\nallow=kitty\nschedule=1 09:00-18:00 1111100\n[x y]\n",
        );
        assert_eq!(m.list[0].id, DND, "dnd remis en tête");
        let t = m.get("travail").unwrap();
        assert_eq!(t.label(), "Bureau");
        assert_eq!(t.allowed, ["kitty"], "sans doublon");
        assert_eq!(t.schedule.days, WEEKDAYS);
        assert!(m.get("x y").is_none(), "identifiant invalide ignoré");
        assert_eq!(m.find("BUREAU").map(|m| m.id.as_str()), Some("travail"));
        assert!(m.allows("travail", "kitty") && !m.allows(DND, "kitty"));

        let id = m.add();
        assert_eq!(id, "mode-1");
        // Le mode du partage d'écran (MLG-479) : gardé, oublié avec son mode.
        m.share = Some(id.clone());
        assert_eq!(Modes::read(&m.render()).share.as_deref(), Some("mode-1"));
        assert!(m.remove(&id));
        assert_eq!(m.share, None);
        assert_eq!(Modes::read("share=absent\n").share, None, "mode inconnu");
        assert!(!m.remove(DND), "un mode livré reste");
    }

    #[test]
    fn plages_horaires() {
        let s = Schedule {
            on: true,
            start: 22 * 60,
            end: 7 * 60,
            days: EVERY_DAY,
        };
        let soir = local(2026, 12, 1, 23, 0);
        let (start, end) = s.window(soir).unwrap();
        assert_eq!(start, local(2026, 12, 1, 22, 0).timestamp());
        assert_eq!(
            end,
            local(2026, 12, 2, 7, 0).timestamp(),
            "fin le lendemain"
        );
        let matin = local(2026, 12, 2, 6, 59);
        assert_eq!(
            s.window(matin),
            Some((start, end)),
            "plage commencée la veille"
        );
        assert_eq!(s.window(local(2026, 12, 2, 7, 0)), None, "fin exclue");
        assert_eq!(s.window(local(2026, 12, 2, 12, 0)), None);
        assert_eq!(Schedule { on: false, ..s }.window(soir), None);

        // Du lundi au vendredi : le 2026-12-05 est un samedi.
        let w = Schedule {
            on: true,
            start: 9 * 60,
            end: 18 * 60,
            days: WEEKDAYS,
        };
        assert!(w.window(local(2026, 12, 4, 10, 0)).is_some());
        assert_eq!(w.window(local(2026, 12, 5, 10, 0)), None);
        assert_eq!(Schedule::parse(&w.render()), Some(w));
    }

    #[test]
    fn une_plage_appliquee_ne_revient_pas() {
        let mut m = Modes::default();
        m.get_mut("nuit").unwrap().schedule.on = true;
        let now = local(2026, 12, 1, 23, 0);
        let (id, start, end) = m.due(now, &[]).unwrap();
        assert_eq!(id, "nuit");
        assert!(start < now.timestamp() && now.timestamp() < end);
        assert_eq!(m.due(now, &[(id, start)]), None);
    }

    #[test]
    fn heures_et_jours() {
        assert_eq!(parse_hhmm("09:05"), Some(545));
        assert_eq!(hhmm(545), "09:05");
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(days_label(EVERY_DAY), crate::i18n::tr("tous les jours"));
    }
}
