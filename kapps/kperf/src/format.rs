//! Mise en forme des tailles, débits et durées (français ou anglais).

/// Taille en unités binaires : octets en français, bytes en anglais.
pub fn octets(b: u64, fr: bool) -> String {
    const FR: [&str; 5] = ["o", "Kio", "Mio", "Gio", "Tio"];
    const EN: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let units = if fr { FR } else { EN };
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i >= 3 || (i > 0 && v < 10.0) {
        format!("{v:.1} {}", units[i])
    } else {
        format!("{v:.0} {}", units[i])
    }
}

/// Débit par seconde (`1.2 Mio/s`).
pub fn debit(par_seconde: f64, fr: bool) -> String {
    format!("{}/s", octets(par_seconde.max(0.0) as u64, fr))
}

/// Durée d'allumage : `3 j 4 h`, `2 h 05`.
pub fn duree(secs: u64, fr: bool) -> String {
    let (d, h, m) = (secs / 86400, (secs % 86400) / 3600, (secs % 3600) / 60);
    match (d > 0, fr) {
        (true, true) => format!("{d} j {h} h"),
        (true, false) => format!("{d} d {h} h"),
        (false, _) => format!("{h} h {m:02}"),
    }
}

/// Lit une taille écrite par une personne : `512M`, `2G`, `1.5 Gio`,
/// `800 MiB`, `1073741824` ; vide : `None`. Unités binaires.
pub fn lire_taille(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let fin = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(s.len());
    let n: f64 = s[..fin].replace(',', ".").parse().ok()?;
    let unite = s[fin..].trim().to_ascii_lowercase();
    let mult: u64 = match unite.chars().next() {
        None | Some('o') | Some('b') => 1,
        Some('k') => 1 << 10,
        Some('m') => 1 << 20,
        Some('g') => 1 << 30,
        Some('t') => 1 << 40,
        _ => return None,
    };
    (n >= 0.0).then_some((n * mult as f64) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailles_debits_durees() {
        assert_eq!(octets(512, true), "512 o");
        assert_eq!(octets(3 * 1024 * 1024 * 1024 / 2, true), "1.5 Gio");
        assert_eq!(octets(1536, false), "1.5 KiB");
        assert_eq!(debit(2.0 * 1024.0 * 1024.0, true), "2.0 Mio/s");
        assert_eq!(duree(90061, true), "1 j 1 h");
        assert_eq!(duree(3720, false), "1 h 02");
    }

    #[test]
    fn tailles_lues() {
        assert_eq!(lire_taille("512M"), Some(512 << 20));
        assert_eq!(lire_taille("1,5 Gio"), Some(3 << 29));
        assert_eq!(lire_taille("2G"), Some(2 << 30));
        assert_eq!(lire_taille("4096"), Some(4096));
        assert_eq!(lire_taille(""), None);
        assert_eq!(lire_taille("douze"), None);
        assert_eq!(lire_taille("3 x"), None);
    }
}
