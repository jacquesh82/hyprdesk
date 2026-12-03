//! Vérification des arguments, en root comme côté hyprdesk : seuls des
//! caractères sans risque pour la ligne de commande des outils, jamais un
//! argument qui commence par `-` (pris pour une option).

use hyprdesk_i18n::tr;

/// Nom de file CUPS.
pub fn queue(f: &str) -> Result<(), String> {
    let ok = !f.is_empty()
        && f.len() <= 127
        && !f.starts_with('-')
        && f.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');
    if ok {
        Ok(())
    } else {
        Err(hyprdesk_i18n::tr!("nom de file invalide : {f}", f = f))
    }
}

/// Adresse d'une imprimante réseau (IPP, IPPS, HTTP(S), DNS-SD), telle que
/// la donne la recherche ou la saisie (déjà nettoyée de ses blancs).
pub fn printer_uri(s: &str) -> Result<(), String> {
    let ok = ["ipp://", "ipps://", "http://", "https://", "dnssd://"]
        .iter()
        .any(|p| s.starts_with(p) && s.len() > p.len())
        && s.len() <= 512
        && !s.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok {
        Ok(())
    } else {
        Err(tr("adresse ipp:// ou ipps:// attendue").to_string())
    }
}

/// Description libre d'une imprimante : une ligne, sans caractère de
/// contrôle, déjà nettoyée de ses blancs.
pub fn description(d: &str) -> Result<(), String> {
    if d.chars().count() <= 127 && d == d.trim() && !d.chars().any(char::is_control) {
        Ok(())
    } else {
        Err(tr("description d'imprimante invalide").to_string())
    }
}

/// Nom de compte ou de groupe (shadow) : minuscules, chiffres, `_` et `-`,
/// une lettre ou `_` d'abord, 32 caractères au plus.
pub fn name(n: &str) -> Result<(), String> {
    let mut c = n.chars();
    let ok = c.next().is_some_and(|p| p.is_ascii_lowercase() || p == '_')
        && n.len() <= 32
        && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if ok {
        Ok(())
    } else {
        Err(tr("nom de compte ou de groupe invalide").to_string())
    }
}

/// Ligne de `locale.gen` : `fr_FR.UTF-8 UTF-8`, `de_DE@euro ISO-8859-15`.
pub fn locale_line(l: &str) -> Result<(), String> {
    let mut parts = l.split(' ');
    let (Some(name), Some(charset), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(locale_invalid(l));
    };
    let name_ok = !name.is_empty()
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.@-".contains(c));
    let charset_ok = !charset.is_empty()
        && charset
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && charset
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if name_ok && charset_ok && l.len() <= 64 {
        Ok(())
    } else {
        Err(locale_invalid(l))
    }
}

fn locale_invalid(l: &str) -> String {
    hyprdesk_i18n::tr!("ligne de langue invalide : {l}", l = l)
}

/// La ligne figure dans `locale.gen` (active ou en commentaire) ou dans la
/// liste des langues prises en charge : on n'ajoute jamais une langue que le
/// système ne connaît pas.
pub fn locale_known(line: &str, locale_gen: &str, supported: &str) -> bool {
    let entry = |raw: &str| {
        let t = raw.trim();
        let t = t.strip_prefix('#').unwrap_or(t).trim();
        t == line
    };
    locale_gen.lines().any(entry) || supported.lines().any(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn langues() {
        assert!(locale_line("fr_FR.UTF-8 UTF-8").is_ok());
        assert!(locale_line("de_DE@euro ISO-8859-15").is_ok());
        for l in [
            "",
            "fr_FR.UTF-8",
            "fr_FR UTF-8 x",
            "fr_FR  UTF-8",
            "-x UTF-8",
            "fr_FR $(id)",
        ] {
            assert!(locale_line(l).is_err(), "{l:?}");
        }
        let gen_ = "# en_US.UTF-8 UTF-8\n#fr_FR.UTF-8 UTF-8  \nde_DE.UTF-8 UTF-8\n";
        assert!(locale_known("fr_FR.UTF-8 UTF-8", gen_, ""));
        assert!(locale_known("de_DE.UTF-8 UTF-8", gen_, ""));
        assert!(locale_known("xx_XX.UTF-8 UTF-8", "", "xx_XX.UTF-8 UTF-8\n"));
        assert!(!locale_known("zz_ZZ.UTF-8 UTF-8", gen_, ""));
    }

    #[test]
    fn imprimantes() {
        assert!(queue("HP_Tango-2.1").is_ok());
        for q in ["", "-x", "a b", "a/b", &"x".repeat(128)] {
            assert!(queue(q).is_err(), "{q:?}");
        }
        assert!(printer_uri("dnssd://HP%20Tango._ipps._tcp.local/").is_ok());
        for u in ["ipp://", "file:///etc/shadow", "ipp://h /p", " ipp://h/p"] {
            assert!(printer_uri(u).is_err(), "{u:?}");
        }
        assert!(description("").is_ok());
        assert!(description("Bureau — 2e étage").is_ok());
        assert!(description(" x").is_err());
        assert!(description("a\tb").is_err());
    }

    #[test]
    fn noms() {
        assert!(name("camille").is_ok());
        assert!(name("_apt").is_ok());
        for n in ["", "Camille", "1abc", "-x", "a b", &"a".repeat(33)] {
            assert!(name(n).is_err(), "{n:?}");
        }
    }
}
