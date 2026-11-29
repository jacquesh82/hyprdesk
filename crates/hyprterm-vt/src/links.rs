// D'après la détection des adresses de kitty (line.c, url_start_at,
// url_end_at) — Copyright (C) 2016 Kovid Goyal <kovid at kovidgoyal.net>,
// GPLv3. Tests traduits de test_url_at (kitty_tests/datatypes.py).

//! Liens sous la souris : lien OSC 8 de la cellule, sinon adresse repérée
//! dans le texte de la ligne.

use crate::line;
use crate::screen::Screen;

/// Préfixes reconnus (`url_prefixes` de kitty).
pub const URL_PREFIXES: [&str; 15] = [
    "file", "ftp", "ftps", "gemini", "git", "gopher", "http", "https", "irc", "ircs", "kitty",
    "mailto", "news", "sftp", "ssh",
];

/// Caractère qui ne peut pas faire partie d'une adresse.
fn stops_url(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\'' | '`' | '\u{0}')
}

/// Ponctuation retirée de la fin d'une adresse.
fn trailing_punct(c: char) -> bool {
    matches!(
        c,
        '.' | ',' | ';' | ':' | '!' | '?' | '\\' | '}' | ']' | '>'
    )
}

/// Adresse qui couvre le caractère `pos` de `chars` : (début, fin comprise).
pub fn url_span(chars: &[char], pos: usize) -> Option<(usize, usize)> {
    if pos >= chars.len() || stops_url(chars[pos]) {
        return None;
    }
    // Début du mot qui contient `pos`.
    let mut ws = pos;
    while ws > 0 && !stops_url(chars[ws - 1]) {
        ws -= 1;
    }
    let mut we = pos;
    while we + 1 < chars.len() && !stops_url(chars[we + 1]) {
        we += 1;
    }
    let word: String = chars[ws..=we].iter().collect();
    // Premier préfixe de schéma dans le mot.
    let (off, scheme_len) = URL_PREFIXES
        .iter()
        .filter_map(|p| {
            let needle = if matches!(*p, "mailto" | "news") {
                format!("{p}:")
            } else {
                format!("{p}://")
            };
            word.find(&needle).map(|i| (i, needle.len()))
        })
        .min()?;
    let start = ws + word[..off].chars().count();
    let mut end = we;
    while end > start && trailing_punct(chars[end]) {
        end -= 1;
    }
    // Il faut quelque chose après le schéma.
    let scheme_chars = word[off..off + scheme_len].chars().count();
    if end < start + scheme_chars || pos > end || pos < start {
        return None;
    }
    Some((start, end))
}

/// Lien sous la cellule `x` de la ligne absolue `abs` : lien OSC 8, sinon
/// adresse du texte.
pub fn link_at(screen: &Screen, abs: i64, x: usize) -> Option<String> {
    let cells = screen.absolute_line(abs)?;
    let c = cells.get(x)?;
    if let Some(url) = screen.hyperlinks.url(c.hyperlink) {
        return Some(url.to_owned());
    }
    // Caractères de la ligne et cellule de chacun.
    let mut chars = Vec::new();
    let mut cell_of = Vec::new();
    let mut lc = Vec::new();
    for (i, cell) in cells.iter().enumerate() {
        if !cell.is_char_start() {
            continue;
        }
        line::cell_text(cell, &screen.store.text, &mut lc);
        let ch = lc.first().and_then(|&c| char::from_u32(c)).unwrap_or(' ');
        chars.push(ch);
        cell_of.push(i);
    }
    let pos = cell_of.iter().rposition(|&i| i <= x)?;
    let (s, e) = url_span(&chars, pos)?;
    Some(chars[s..=e].iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    fn end_at(s: &str, pos: usize) -> Option<usize> {
        url_span(&c(s), pos).map(|(_, e)| e)
    }

    fn start_at(s: &str, pos: usize) -> Option<usize> {
        url_span(&c(s), pos).map(|(st, _)| st)
    }

    #[test]
    fn kitty_url_at() {
        assert_eq!(start_at("file:///etc/test", 0), Some(0));
        for trail in ['.', ',', '\\', '}', ']', '>'] {
            let s = format!("http://xyz.com{trail}");
            assert_eq!(end_at(&s, 0), Some(s.chars().count() - 2), "{s}");
        }
        let s = "http://xyz.com)";
        assert_eq!(end_at(s, 0), Some(s.len() - 1));
        let s = "ftp://abc/";
        assert_eq!(end_at(s, 0), Some(s.len() - 1));
        let s = "http://-abcd] ";
        assert_eq!(end_at(s, 0), Some(s.len() - 3));
        let s = "http://ab.de           ";
        assert_eq!(start_at(s, 4), Some(0));
        assert_eq!(start_at(s, 5), Some(0));
        for n in 0..7 {
            for scheme in ["http", "https", "ftp", "file"] {
                let s = format!("{}{scheme}://acme.com", " ".repeat(n));
                for i in 0..n {
                    assert_eq!(start_at(&s, i), None, "{s} {i}");
                }
                for i in n..s.len() {
                    assert_eq!(start_at(&s, i), Some(n), "{s} {i}");
                }
            }
        }
        let s = "b https://testing.me a";
        let l = s.len();
        for i in [0, 1, l - 1, l - 2] {
            assert_eq!(start_at(s, i), None, "{i}");
        }
        for i in 2..l - 2 {
            assert_eq!(start_at(s, i), Some(2), "{i}");
        }
        for t in [
            "https:// testing.me a",
            "h ttp://acme.com",
            "http: //acme.com",
            "http:/ /acme.com",
        ] {
            for i in 0..t.len() {
                assert_eq!(start_at(t, i), None, "{t} {i}");
            }
        }
        assert_eq!(end_at(" xxxxxtekljhgdkjgd", 0), None);
        for trail in ['/', '-', '&'] {
            let s = format!("http://a.b?q=1{trail}");
            assert_eq!(end_at(&s, 1), Some(s.len() - 1));
        }
        let s = "http://a.b.";
        assert_eq!(end_at(s, 0), Some(s.len() - 2));
        assert_eq!(end_at("mailto:moi@example.org,", 3), Some(21));
    }

    #[test]
    fn link_under_cell() {
        let mut s = Screen::new(3, 60, 10);
        crate::Parser::new().feed(
            b"voir https://exemple.org/a?b=1. ou \x1b]8;;file:///tmp/x\x1b\\ici\x1b]8;;\x1b\\ !",
            &mut s,
        );
        let abs = s.absolute_line_of_visible(0);
        assert_eq!(
            link_at(&s, abs, 10).as_deref(),
            Some("https://exemple.org/a?b=1")
        );
        assert_eq!(link_at(&s, abs, 2), None);
        let ici = s.line_text(0).find("ici").unwrap();
        assert_eq!(link_at(&s, abs, ici + 1).as_deref(), Some("file:///tmp/x"));
    }
}
