//! Langue et région (MLG-469) : la langue des applications et les formats
//! régionaux de la session, le premier jour de la semaine et l'heure sur 12
//! ou 24 heures des calendriers et des horloges de hyprdesk.
//!
//! Quatre réglages (`settings.lua`), vides par défaut :
//!
//! - `locale_apps` : la locale de `LANG` (`fr_FR.UTF-8`), celle du système
//!   sinon ;
//! - `locale_formats` : la région, posée sur [`FORMAT_VARS`] (dates, nombres,
//!   monnaie, papier, mesures), celle de la langue des applications sinon ;
//! - `locale_first_weekday` : `monday`, `sunday`, `saturday`, celui de la
//!   région sinon ;
//! - `locale_hours` : `24` ou `12`, celle de la région sinon.
//!
//! Les deux premiers vont dans `env.lua` ([`env_vars`]) : ils valent pour
//! les applications lancées ensuite par Hyprland, et pour toute la session à
//! la connexion suivante. Les deux derniers sont appliqués dans hyprdesk
//! ([`apply`], [`week_start`], [`clock_format`]).
//!
//! Une locale n'est utilisable que générée (`locale -a`) : la liste des
//! locales possibles est celle de la glibc (`/usr/share/i18n/SUPPORTED`),
//! leurs noms et leurs formats viennent de `pure-rust-locales` (les données
//! de la glibc, sans qu'elles soient générées). [`generate_argv`] ajoute la
//! ligne à `/etc/locale.gen` et lance `locale-gen` par pkexec.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use chrono::{Locale, Weekday};
use pure_rust_locales::locale_match;

/// Variables posées par la région : tout sauf la langue des messages, l'ordre
/// de tri et la classe des caractères, qui suivent `LANG`.
pub const FORMAT_VARS: &[&str] = &[
    "LC_TIME",
    "LC_NUMERIC",
    "LC_MONETARY",
    "LC_PAPER",
    "LC_MEASUREMENT",
];

/// Locales que la glibc sait générer.
pub const SUPPORTED: &str = "/usr/share/i18n/SUPPORTED";
/// Liste des locales générées par `locale-gen`.
pub const LOCALE_GEN: &str = "/etc/locale.gen";

/// Valeurs de `locale_first_weekday`.
pub const WEEKDAYS: &[&str] = &["monday", "sunday", "saturday"];
/// Valeurs de `locale_hours`.
pub const HOURS: &[&str] = &["24", "12"];

/// Une locale de la glibc : son nom (`fr_FR.UTF-8`) et sa ligne de
/// `locale.gen` (`fr_FR.UTF-8 UTF-8`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    pub name: String,
    pub line: String,
}

/// Locale de `pure-rust-locales` pour un nom de la glibc
/// (`langue[_territoire][.codage][@variante]`) ; `None` : inconnue.
pub fn chrono_of(name: &str) -> Option<Locale> {
    let (head, modifier) = match name.split_once('@') {
        Some((h, m)) => (h, Some(m)),
        None => (name, None),
    };
    let base = head.split('.').next().unwrap_or("");
    if base.is_empty() || matches!(base, "C" | "POSIX") {
        return None;
    }
    let key = match modifier {
        Some(m) => format!("{base}@{m}"),
        None => base.to_string(),
    };
    Locale::try_from(key.as_str()).ok()
}

/// Valeur acceptée pour `locale_apps` ou `locale_formats` : vide, ou un nom
/// de locale connu, sans caractère qui sortirait d'une chaîne Lua.
pub fn valid(s: &str) -> bool {
    s.is_empty()
        || (s.len() < 64
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '@' | '.' | '-'))
            && chrono_of(s).is_some())
}

/// Forme comparable d'un nom : `locale -a` écrit `fr_FR.utf8`.
pub fn normalize(name: &str) -> String {
    name.to_ascii_lowercase().replace("utf-8", "utf8")
}

/// Locales UTF-8 de `SUPPORTED`, dans l'ordre du fichier.
pub fn parse_supported(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let (name, charset) = l.split_once(char::is_whitespace)?;
            (charset.trim() == "UTF-8" && chrono_of(name).is_some()).then(|| Entry {
                name: name.to_string(),
                line: format!("{name} UTF-8"),
            })
        })
        .collect()
}

/// Locales générées (formes de [`normalize`]).
pub fn parse_generated(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(normalize)
        .collect()
}

pub fn supported() -> Vec<Entry> {
    std::fs::read_to_string(SUPPORTED)
        .map(|t| parse_supported(&t))
        .unwrap_or_default()
}

pub fn generated() -> BTreeSet<String> {
    std::process::Command::new("locale")
        .arg("-a")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_generated(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

pub fn is_generated(set: &BTreeSet<String>, name: &str) -> bool {
    set.contains(&normalize(name))
}

/// La génération est possible sur ce poste : `locale.gen` et `locale-gen`
/// (Arch, Debian ; Fedora passe par des paquets de langues).
pub fn can_generate() -> bool {
    std::path::Path::new(LOCALE_GEN).exists()
        && std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("locale-gen").is_file()))
}

/// Script root de la génération : la ligne (`$1`) ajoutée à `locale.gen`
/// si elle n'y est pas déjà active, puis `locale-gen`. La ligne passe en
/// argument, jamais dans le texte du script.
const GEN_SCRIPT: &str = r#"set -e
awk -v l="$1" '{ sub(/[ \t]+$/, "") } $0 == l { f = 1 } END { exit !f }' /etc/locale.gen \
  || printf '%s\n' "$1" >> /etc/locale.gen
exec locale-gen"#;

/// Commande de génération de `entry` (pkexec).
pub fn generate_argv(entry: &Entry) -> Vec<String> {
    vec![
        "pkexec".into(),
        "/bin/sh".into(),
        "-c".into(),
        GEN_SCRIPT.into(),
        "sh".into(),
        entry.line.clone(),
    ]
}

/// Génère `entry` (attend l'agent polkit : hors du fil de l'interface).
pub fn generate(entry: &Entry) -> Result<(), String> {
    // Par hyprdesk-helper (MLG-507) : la ligne vérifiée en root, sans shell ;
    // sinon l'ancien script.
    let verb = hyprdesk_helper::Verb::LocaleGenerate {
        line: entry.line.clone(),
    };
    match hyprdesk_helper::client::run(&verb) {
        Err(hyprdesk_helper::client::Error::Unavailable) => {}
        r => return r.map_err(|e| e.to_string()),
    }
    let argv = generate_argv(entry);
    let o = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .output()
        .map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(crate::polkit::pkexec_failure(
            crate::i18n::tr("Génération de la langue"),
            o.status.code(),
            &String::from_utf8_lossy(&o.stderr),
        ))
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Nom lisible d'une locale, dans sa langue : « Français (France) ».
pub fn label(name: &str) -> String {
    let Some(l) = chrono_of(name) else {
        return name.to_string();
    };
    let lang = locale_match!(l => LC_ADDRESS::LANG_NAME).unwrap_or("");
    let country = locale_match!(l => LC_ADDRESS::COUNTRY_NAME).unwrap_or("");
    let modifier = name.split_once('@').map(|(_, m)| m);
    let mut s = if lang.is_empty() {
        name.to_string()
    } else {
        capitalize(lang)
    };
    if !country.is_empty() {
        s = format!("{s} ({country})");
    }
    if let Some(m) = modifier {
        s = format!("{s} · {m}");
    }
    s
}

/// Formats d'une locale, d'après les données de la glibc.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Formats {
    pub decimal: &'static str,
    pub thousands: &'static str,
    pub grouping: &'static [i64],
    pub currency: &'static str,
    pub mon_decimal: &'static str,
    pub mon_thousands: &'static str,
    pub mon_grouping: &'static [i64],
    pub frac_digits: i64,
    /// Symbole avant le montant.
    pub cs_precedes: bool,
    /// Espace entre le symbole et le montant.
    pub sep_by_space: bool,
    /// Date courte (`%d/%m/%Y`).
    pub date: &'static str,
    pub first_weekday: Weekday,
    pub twelve_hours: bool,
}

const WEEK: [Weekday; 7] = [
    Weekday::Mon,
    Weekday::Tue,
    Weekday::Wed,
    Weekday::Thu,
    Weekday::Fri,
    Weekday::Sat,
    Weekday::Sun,
];

fn weekday_from_monday(n: i64) -> Weekday {
    WEEK[n.rem_euclid(7) as usize]
}

/// Premier jour de la semaine de la glibc : `week` donne un jour de
/// référence (le plus souvent le dimanche 30 novembre 1997), `first_weekday`
/// le rang du premier jour à partir de lui (1 : ce jour même).
fn first_weekday_of(week: Option<&[i64]>, first: Option<i64>) -> Weekday {
    use chrono::Datelike;
    let base = week
        .and_then(|w| w.get(1).copied())
        .and_then(|d| {
            chrono::NaiveDate::from_ymd_opt(
                (d / 10000) as i32,
                (d / 100 % 100) as u32,
                (d % 100) as u32,
            )
        })
        .map(|d| d.weekday())
        .unwrap_or(Weekday::Sun);
    weekday_from_monday(base.num_days_from_monday() as i64 + first.unwrap_or(1) - 1)
}

pub fn formats(l: Locale) -> Formats {
    let t_fmt = locale_match!(l => LC_TIME::T_FMT);
    Formats {
        decimal: locale_match!(l => LC_NUMERIC::DECIMAL_POINT),
        thousands: locale_match!(l => LC_NUMERIC::THOUSANDS_SEP),
        grouping: locale_match!(l => LC_NUMERIC::GROUPING),
        currency: locale_match!(l => LC_MONETARY::CURRENCY_SYMBOL),
        mon_decimal: locale_match!(l => LC_MONETARY::MON_DECIMAL_POINT),
        mon_thousands: locale_match!(l => LC_MONETARY::MON_THOUSANDS_SEP),
        mon_grouping: locale_match!(l => LC_MONETARY::MON_GROUPING),
        frac_digits: locale_match!(l => LC_MONETARY::FRAC_DIGITS),
        cs_precedes: locale_match!(l => LC_MONETARY::P_CS_PRECEDES) == 1,
        sep_by_space: locale_match!(l => LC_MONETARY::P_SEP_BY_SPACE) >= 1,
        date: locale_match!(l => LC_TIME::D_FMT),
        first_weekday: first_weekday_of(
            locale_match!(l => LC_TIME::WEEK),
            locale_match!(l => LC_TIME::FIRST_WEEKDAY),
        ),
        twelve_hours: ["%I", "%l", "%r"].iter().any(|p| t_fmt.contains(p)),
    }
}

/// Partie entière groupée par milliers selon `grouping` (la dernière taille
/// se répète ; 0 ou -1 : plus de groupes).
fn group(int: &str, sep: &str, grouping: &[i64]) -> String {
    let digits: Vec<char> = int.chars().collect();
    let mut sizes = grouping.iter().copied().filter(|&g| g != 0).peekable();
    let mut groups: Vec<String> = Vec::new();
    let mut end = digits.len();
    let mut size = sizes.next().unwrap_or(-1);
    while end > 0 {
        if size <= 0 || (size as usize) >= end {
            groups.push(digits[..end].iter().collect());
            break;
        }
        let start = end - size as usize;
        groups.push(digits[start..end].iter().collect());
        end = start;
        if let Some(n) = sizes.next() {
            size = n;
        }
    }
    groups.reverse();
    groups.join(sep)
}

fn number_with(x: f64, decimals: usize, point: &str, sep: &str, grouping: &[i64]) -> String {
    let s = format!("{:.*}", decimals, x.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::new();
    if x < 0.0 {
        out.push('-');
    }
    out += &group(int, sep, grouping);
    if !frac.is_empty() {
        out += if point.is_empty() { "." } else { point };
        out += frac;
    }
    out
}

impl Formats {
    pub fn number(&self, x: f64, decimals: usize) -> String {
        number_with(x, decimals, self.decimal, self.thousands, self.grouping)
    }

    pub fn money(&self, x: f64) -> String {
        let n = number_with(
            x,
            self.frac_digits.clamp(0, 4) as usize,
            self.mon_decimal,
            self.mon_thousands,
            self.mon_grouping,
        );
        let space = if self.sep_by_space { "\u{a0}" } else { "" };
        if self.cs_precedes {
            format!("{}{space}{n}", self.currency)
        } else {
            format!("{n}{space}{}", self.currency)
        }
    }
}

/// Nom de la région en vigueur : la région choisie, sinon la langue des
/// applications, sinon celle de l'environnement (`LC_ALL`, `LC_TIME`, `LANG`).
pub fn effective(formats: &str, apps: &str, env: impl Fn(&str) -> Option<String>) -> String {
    if !formats.is_empty() {
        return formats.to_string();
    }
    if !apps.is_empty() {
        return apps.to_string();
    }
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .find_map(|k| env(k).filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

/// Langue des applications en vigueur : celle choisie, sinon `LANG`.
pub fn effective_apps(apps: &str, env: impl Fn(&str) -> Option<String>) -> String {
    if apps.is_empty() {
        env("LANG").unwrap_or_default()
    } else {
        apps.to_string()
    }
}

/// Variables de `env.lua` : `LANG` et les variables de la région.
pub fn env_vars(apps: &str, formats: &str) -> Vec<(&'static str, String)> {
    let mut v = Vec::new();
    if !apps.is_empty() {
        v.push(("LANG", apps.to_string()));
    }
    if !formats.is_empty() {
        for k in FORMAT_VARS {
            v.push((*k, formats.to_string()));
        }
    }
    v
}

// ---------------------------------------------------------------------------
// Dans hyprdesk : premier jour et heure sur 12 heures.

static WEEK_START: AtomicU8 = AtomicU8::new(0);
static TWELVE: AtomicBool = AtomicBool::new(false);

/// Premier jour et heure sur 12 heures en vigueur pour ces réglages.
pub fn resolve(
    apps: &str,
    formats_name: &str,
    first_weekday: &str,
    hours: &str,
    env: impl Fn(&str) -> Option<String>,
) -> (Weekday, bool) {
    let region = chrono_of(&effective(formats_name, apps, env)).map(formats);
    let week = match first_weekday {
        "monday" => Weekday::Mon,
        "sunday" => Weekday::Sun,
        "saturday" => Weekday::Sat,
        _ => region.map_or(Weekday::Mon, |f| f.first_weekday),
    };
    let twelve = match hours {
        "24" => false,
        "12" => true,
        _ => region.is_some_and(|f| f.twelve_hours),
    };
    (week, twelve)
}

/// Pose le premier jour et l'heure des calendriers et horloges de hyprdesk.
pub fn apply(g: &crate::config::General) {
    let (week, twelve) = resolve(
        &g.locale_apps,
        &g.locale_formats,
        &g.locale_first_weekday,
        &g.locale_hours,
        |k| std::env::var(k).ok(),
    );
    WEEK_START.store(week.num_days_from_monday() as u8, Ordering::Relaxed);
    TWELVE.store(twelve, Ordering::Relaxed);
}

pub fn week_start() -> Weekday {
    weekday_from_monday(WEEK_START.load(Ordering::Relaxed) as i64)
}

/// Rang de `d` dans la semaine de hyprdesk (0 : son premier jour).
pub fn days_from_week_start(d: Weekday) -> u32 {
    (d.num_days_from_monday() + 7 - week_start().num_days_from_monday()) % 7
}

pub fn twelve_hours() -> bool {
    TWELVE.load(Ordering::Relaxed)
}

/// Format d'heure de hyprdesk avec le réglage en vigueur (voir
/// [`clock_format_with`]).
pub fn clock_format(fmt: &str, hour: u32, locale: Locale) -> Cow<'_, str> {
    clock_format_with(fmt, twelve_hours(), hour, locale)
}

/// Sur 12 heures, `%H`, `%k`, `%R` et `%T` passent à `%-I`, suivis de
/// l'indicateur du matin ou du soir après les minutes et secondes qui les
/// suivent ; un format déjà sur 12 heures est laissé. Sans indicateur dans
/// la langue (`fr_FR`), « AM » ou « PM » d'après `hour`.
pub fn clock_format_with(fmt: &str, twelve: bool, hour: u32, locale: Locale) -> Cow<'_, str> {
    if !twelve
        || ["%I", "%l", "%r", "%p", "%P"]
            .iter()
            .any(|p| fmt.contains(p))
    {
        return Cow::Borrowed(fmt);
    }
    let am_pm = locale_match!(locale => LC_TIME::AM_PM);
    let marker = if am_pm.iter().all(|s| !s.is_empty()) {
        "%p"
    } else if hour < 12 {
        "AM"
    } else {
        "PM"
    };
    let mut out = String::with_capacity(fmt.len() + 4);
    let mut rest = fmt;
    let mut changed = false;
    while let Some(i) = rest.find('%') {
        out += &rest[..i];
        let tail = &rest[i..];
        let (repl, len) = if tail.starts_with("%H") || tail.starts_with("%k") {
            ("%-I", 2)
        } else if tail.starts_with("%-H") || tail.starts_with("%-k") {
            ("%-I", 3)
        } else if tail.starts_with("%R") {
            ("%-I:%M", 2)
        } else if tail.starts_with("%T") {
            ("%-I:%M:%S", 2)
        } else {
            let n = tail.chars().nth(1).map_or(1, |c| 1 + c.len_utf8());
            out += &tail[..n];
            rest = &tail[n..];
            continue;
        };
        out += repl;
        rest = &tail[len..];
        while let Some(r) = rest
            .strip_prefix(":%M")
            .or_else(|| rest.strip_prefix(":%S"))
        {
            out += &rest[..3];
            rest = r;
        }
        out.push(' ');
        out += marker;
        changed = true;
    }
    out += rest;
    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(fmt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms() {
        assert_eq!(chrono_of("fr_FR.UTF-8"), Some(Locale::fr_FR));
        assert_eq!(
            chrono_of("ca_ES.UTF-8@valencia"),
            Some(Locale::ca_ES_valencia)
        );
        assert_eq!(chrono_of("C.UTF-8"), None);
        assert_eq!(chrono_of(""), None);
        assert!(valid("") && valid("de_DE.UTF-8"));
        assert!(!valid("fr_FR.UTF-8\"") && !valid("xx_YY.UTF-8"));
        assert_eq!(normalize("fr_FR.UTF-8"), "fr_fr.utf8");
        assert_eq!(label("fr_FR.UTF-8"), "Français (France)");
        assert_eq!(label("de_CH.UTF-8"), "Deutsch (Schweiz)");
        assert!(label("ca_ES.UTF-8@valencia").ends_with("· valencia"));
    }

    #[test]
    fn listes() {
        let s = "aa_DJ.UTF-8 UTF-8\naa_DJ/ISO-8859-1 ISO-8859-1\nfr_FR.UTF-8 UTF-8\nfr_FR@euro ISO-8859-15\nC.UTF-8 UTF-8\n";
        let e = parse_supported(s);
        assert_eq!(
            e.iter().map(|e| e.line.as_str()).collect::<Vec<_>>(),
            ["aa_DJ.UTF-8 UTF-8", "fr_FR.UTF-8 UTF-8"]
        );
        let g = parse_generated("C\nC.utf8\nen_US.utf8\nPOSIX\n");
        assert!(is_generated(&g, "en_US.UTF-8") && !is_generated(&g, "fr_FR.UTF-8"));
    }

    #[test]
    fn formats_des_regions() {
        let fr = formats(Locale::fr_FR);
        assert_eq!(fr.first_weekday, Weekday::Mon);
        assert!(!fr.twelve_hours);
        assert_eq!(fr.number(1234567.891, 2), "1\u{202f}234\u{202f}567,89");
        assert_eq!(fr.money(-1234.5), "-1\u{202f}234,50\u{a0}€");
        let us = formats(Locale::en_US);
        assert_eq!(us.first_weekday, Weekday::Sun);
        assert!(us.twelve_hours);
        assert_eq!(us.number(1234567.891, 2), "1,234,567.89");
        assert_eq!(us.money(1234.5), "$1,234.50");
        assert_eq!(us.date, "%m/%d/%Y");
        // Groupes indiens : 3 puis 2.
        assert_eq!(group("123456789", ",", &[3, 2]), "12,34,56,789");
        assert_eq!(group("12", ",", &[3]), "12");
        assert_eq!(group("1234", ",", &[]), "1234");
    }

    #[test]
    fn region_en_vigueur() {
        let env = |k: &str| (k == "LANG").then(|| "en_US.UTF-8".to_string());
        assert_eq!(effective("", "", env), "en_US.UTF-8");
        assert_eq!(effective("", "de_DE.UTF-8", env), "de_DE.UTF-8");
        assert_eq!(effective("fr_FR.UTF-8", "de_DE.UTF-8", env), "fr_FR.UTF-8");
        assert_eq!(resolve("", "", "", "", env), (Weekday::Sun, true));
        assert_eq!(
            resolve("", "fr_FR.UTF-8", "", "", env),
            (Weekday::Mon, false)
        );
        assert_eq!(
            resolve("", "fr_FR.UTF-8", "saturday", "12", env),
            (Weekday::Sat, true)
        );
        assert_eq!(resolve("", "", "", "", |_| None), (Weekday::Mon, false));
    }

    #[test]
    fn variables() {
        assert!(env_vars("", "").is_empty());
        let v = env_vars("en_US.UTF-8", "fr_FR.UTF-8");
        assert_eq!(v[0], ("LANG", "en_US.UTF-8".to_string()));
        assert_eq!(v.len(), 1 + FORMAT_VARS.len());
        assert!(v.contains(&("LC_TIME", "fr_FR.UTF-8".to_string())));
    }

    #[test]
    fn heures() {
        let f = |s, h| clock_format_with(s, true, h, Locale::en_US).into_owned();
        assert_eq!(f("%H:%M", 9), "%-I:%M %p");
        assert_eq!(f("%a %d %b  %H:%M", 9), "%a %d %b  %-I:%M %p");
        assert_eq!(f("%H:%M:%S", 9), "%-I:%M:%S %p");
        assert_eq!(f("%H:%M\n%d/%m/%Y", 9), "%-I:%M %p\n%d/%m/%Y");
        assert_eq!(f("%R", 9), "%-I:%M %p");
        assert_eq!(f("%I:%M %p", 9), "%I:%M %p");
        assert_eq!(f("%d/%m", 9), "%d/%m");
        assert_eq!(f("100%% %H", 9), "100%% %-I %p");
        let fr = |h| clock_format_with("%H:%M", true, h, Locale::fr_FR).into_owned();
        assert_eq!((fr(9), fr(21)), ("%-I:%M AM".into(), "%-I:%M PM".into()));
        assert_eq!(clock_format_with("%H:%M", false, 9, Locale::en_US), "%H:%M");
    }

    #[test]
    fn script_de_generation() {
        let e = Entry {
            name: "fr_FR.UTF-8".into(),
            line: "fr_FR.UTF-8 UTF-8".into(),
        };
        let a = generate_argv(&e);
        assert_eq!(a[0], "pkexec");
        assert_eq!(a.last().unwrap(), "fr_FR.UTF-8 UTF-8");
        assert!(!a[3].contains("fr_FR"));
    }
}
