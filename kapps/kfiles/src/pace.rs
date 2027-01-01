//! Vitesse d'une copie et temps qu'il lui reste.
//!
//! Copier et comparer n'avancent pas à la même allure : chacun a sa vitesse,
//! mesurée sur ses vingt dernières secondes de travail. Tant qu'aucune
//! comparaison n'a commencé, on la suppose aussi rapide que la copie.

use crate::{
    locale::Lang,
    operations::{Phase, Progress},
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Durée de travail sur laquelle la vitesse est moyennée, en secondes.
const WINDOW: f64 = 20.;

#[derive(Debug, Default)]
struct Rate {
    samples: VecDeque<(f64, u64)>,
    /// Dernière vitesse non nulle, en octets par seconde.
    known: Option<f64>,
}

impl Rate {
    fn add(&mut self, seconds: f64, bytes: u64) {
        self.samples.push_back((seconds, bytes));
        let mut total: f64 = self.samples.iter().map(|sample| sample.0).sum();
        while let Some(&(oldest, _)) = self.samples.front()
            && total - oldest >= WINDOW
        {
            total -= oldest;
            self.samples.pop_front();
        }
        self.known = self.current().or(self.known);
    }

    /// Rien pendant la première seconde, ni quand rien n'avance.
    fn current(&self) -> Option<f64> {
        let (seconds, bytes) = self
            .samples
            .iter()
            .fold((0., 0), |sum, sample| (sum.0 + sample.0, sum.1 + sample.1));
        (seconds >= 1. && bytes > 0).then_some(bytes as f64 / seconds)
    }
}

#[derive(Debug, Default)]
pub struct Pace {
    last: Option<(Instant, Progress)>,
    copy: Rate,
    check: Rate,
}

impl Pace {
    pub fn record(&mut self, now: Instant, progress: Progress) {
        let Some((then, before)) = self.last.replace((now, progress)) else {
            return;
        };
        let seconds = now.saturating_duration_since(then).as_secs_f64();
        match progress.phase {
            Phase::Copy => self
                .copy
                .add(seconds, progress.bytes.saturating_sub(before.bytes)),
            Phase::Check => self
                .check
                .add(seconds, progress.checked.saturating_sub(before.checked)),
            Phase::Finish => {}
        }
    }

    /// Le temps passé en pause ne compte pas.
    pub fn hold(&mut self) {
        self.last = None;
    }

    /// Vitesse de ce qui se fait en ce moment, en octets par seconde.
    pub fn speed(&self) -> Option<u64> {
        match self.last?.1.phase {
            Phase::Copy => self.copy.current(),
            Phase::Check => self.check.current(),
            Phase::Finish => None,
        }
        .map(|speed| speed as u64)
    }

    /// Temps restant, comparaison comprise.
    pub fn remaining(&self) -> Option<Duration> {
        let (_, progress) = self.last?;
        let copy = progress.total_bytes.saturating_sub(progress.bytes) as f64;
        let check = progress.total_checked.saturating_sub(progress.checked) as f64;
        if copy + check == 0. {
            return None;
        }
        let time = |bytes: f64, speed: Option<f64>| {
            if bytes == 0. {
                Some(0.)
            } else {
                speed.map(|speed| bytes / speed)
            }
        };
        let seconds =
            time(copy, self.copy.known)? + time(check, self.check.known.or(self.copy.known))?;
        Duration::try_from_secs_f64(seconds).ok()
    }
}

/// « 45 s », « 12 min », « 1 h 05 ».
fn duration(time: Duration) -> String {
    let seconds = time.as_secs();
    let minutes = seconds.div_ceil(60);
    match seconds {
        0..60 => format!("{} s", seconds.div_ceil(5).max(1) * 5),
        60..3600 if minutes < 60 => format!("{minutes} min"),
        _ => format!("{} h {:02}", minutes / 60, minutes % 60),
    }
}

/// « reste 12 min ».
pub fn left(lang: Lang, time: Duration) -> String {
    let time = duration(time);
    if lang.french() {
        format!("reste {time}")
    } else {
        format!("{time} left")
    }
}

/// « fin vers 14:22 » ; un autre jour, avec sa date.
pub fn end(lang: Lang, now: chrono::NaiveDateTime, time: Duration) -> Option<String> {
    let end = now.checked_add_signed(chrono::Duration::from_std(time).ok()?)?;
    let french = lang.french();
    let format = match (end.date() == now.date(), french) {
        (true, _) => "%H:%M",
        (false, true) => "%d/%m %H:%M",
        (false, false) => "%b %-d %H:%M",
    };
    let at = end.format(format);
    Some(if french {
        format!("fin vers {at}")
    } else {
        format!("done around {at}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    fn copying(bytes: u64) -> Progress {
        Progress {
            bytes: bytes * MIB,
            total_bytes: 1000 * MIB,
            total_checked: 1000 * MIB,
            ..Progress::default()
        }
    }

    #[test]
    fn the_time_left_includes_the_check() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut pace = Pace::default();
        pace.record(at(0), copying(0));
        assert_eq!((pace.speed(), pace.remaining()), (None, None));
        pace.record(at(2), copying(200));
        assert_eq!(pace.speed(), Some(100 * MIB));
        // 800 à copier, 1000 à comparer, supposés à la même vitesse.
        assert_eq!(pace.remaining(), Some(Duration::from_secs(18)));
        pace.record(at(10), copying(1000));
        let check = |checked| Progress {
            checked: checked * MIB,
            phase: Phase::Check,
            ..copying(1000)
        };
        pace.record(at(12), check(400));
        assert_eq!(pace.speed(), Some(200 * MIB));
        assert_eq!(pace.remaining(), Some(Duration::from_secs(3)));
        // Un trou se lit sans avancer : plus de vitesse, le reste demeure.
        for second in 13..40 {
            pace.record(at(second), check(400));
        }
        assert_eq!(pace.speed(), None);
        assert!(pace.remaining().is_some());
        let finishing = Progress {
            phase: Phase::Finish,
            ..check(1000)
        };
        pace.record(at(41), finishing);
        assert_eq!((pace.speed(), pace.remaining()), (None, None));
    }

    #[test]
    fn a_pause_does_not_slow_the_copy_down() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut pace = Pace::default();
        pace.record(at(0), copying(0));
        pace.record(at(2), copying(200));
        pace.hold();
        pace.record(at(3600), copying(200));
        pace.record(at(3602), copying(400));
        assert_eq!(pace.speed(), Some(100 * MIB));
    }

    #[test]
    fn times_read_naturally() {
        let text = |seconds| duration(Duration::from_secs(seconds));
        assert_eq!(text(0), "5 s");
        assert_eq!(text(42), "45 s");
        assert_eq!(text(61), "2 min");
        assert_eq!(text(3599), "1 h 00");
        assert_eq!(text(3900), "1 h 05");
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 31)
            .unwrap()
            .and_hms_opt(23, 30, 0)
            .unwrap();
        let lang = Lang::new(Some("fr"));
        let end = |minutes: u64| end(lang, now, Duration::from_secs(60 * minutes)).unwrap();
        assert_eq!(end(10), "fin vers 23:40");
        assert_eq!(end(60), "fin vers 01/01 00:30");
        assert_eq!(left(lang, Duration::from_secs(660)), "reste 11 min");
    }
}
