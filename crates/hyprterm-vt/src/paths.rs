//! Chemins sous la souris (MLG-598) : le mot qui contient un « / » sous la
//! cellule, recollé à travers les fins de ligne.
//!
//! Une sortie coupe souvent un long chemin à la largeur de la fenêtre : le
//! terminal le replie de lui-même, ou le programme passe à la ligne et
//! remet son retrait (listes en Markdown). Quand un morceau touche le bord
//! droit, le suivant est le premier mot de la ligne d'après. Rien ici ne
//! dit lequel existe : la liste va du plus long recollé au morceau seul, et
//! l'application garde le premier qui existe.

use crate::line;
use crate::screen::Screen;

/// Lignes recollées au plus, de part et d'autre.
const JOINS: usize = 6;

/// Sépare deux mots ; ces caractères ne font jamais partie d'un chemin.
fn stops(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c, '"' | '`' | '<' | '>' | '|' | '\u{0}')
}

/// Retirés au début d'un chemin.
fn leading(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '\'' | '«')
}

/// Retirés à la fin d'un chemin.
fn trailing(c: char) -> bool {
    matches!(
        c,
        '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '\'' | '»'
    )
}

/// Caractères de la ligne absolue `abs` (un par caractère, larges compris)
/// et la cellule où commence chacun.
fn line_chars(screen: &Screen, abs: i64) -> Option<(Vec<char>, Vec<usize>)> {
    let cells = screen.absolute_line(abs)?;
    let (mut chars, mut cell_of, mut lc) = (Vec::new(), Vec::new(), Vec::new());
    for (i, cell) in cells.iter().enumerate() {
        if !cell.is_char_start() {
            continue;
        }
        lc.clear();
        line::cell_text(cell, &screen.store.text, &mut lc);
        chars.push(lc.first().and_then(|&c| char::from_u32(c)).unwrap_or(' '));
        cell_of.push(i);
    }
    Some((chars, cell_of))
}

/// Le mot qui couvre `pos` : (début, fin comprise).
fn word(chars: &[char], pos: usize) -> Option<(usize, usize)> {
    if pos >= chars.len() || stops(chars[pos]) {
        return None;
    }
    let (mut s, mut e) = (pos, pos);
    while s > 0 && !stops(chars[s - 1]) {
        s -= 1;
    }
    while e + 1 < chars.len() && !stops(chars[e + 1]) {
        e += 1;
    }
    Some((s, e))
}

/// La ligne touche le bord droit : son dernier caractère n'est pas blanc.
fn full(chars: &[char], cell_of: &[usize], columns: usize) -> bool {
    match (chars.last(), cell_of.last()) {
        (Some(&c), Some(&cell)) => !stops(c) && cell + 1 >= columns.saturating_sub(1),
        _ => false,
    }
}

/// Le dernier mot d'une ligne pleine (la suite est sur la ligne d'après).
fn tail(screen: &Screen, abs: i64) -> Option<String> {
    let (chars, cell_of) = line_chars(screen, abs)?;
    if !full(&chars, &cell_of, screen.columns()) {
        return None;
    }
    let (s, e) = word(&chars, chars.len() - 1)?;
    Some(chars[s..=e].iter().collect())
}

/// Le premier mot de la ligne, après son retrait ; s'il touche aussi le
/// bord droit, vrai en second.
fn head(screen: &Screen, abs: i64) -> Option<(String, bool)> {
    let (chars, cell_of) = line_chars(screen, abs)?;
    let first = chars.iter().position(|&c| !stops(c))?;
    let (s, e) = word(&chars, first)?;
    let to_edge = e + 1 == chars.len() && full(&chars, &cell_of, screen.columns());
    Some((chars[s..=e].iter().collect(), to_edge))
}

/// Ponctuation d'encadrement retirée.
fn trim(raw: &str) -> &str {
    raw.trim_start_matches(leading).trim_end_matches(trailing)
}

/// Les chemins possibles sous la cellule `x` de la ligne absolue `abs`, du
/// plus long recollé au mot seul ; vide s'il n'y a pas de « / » ou si c'est
/// une adresse (`scheme://`).
pub fn path_candidates(screen: &Screen, abs: i64, x: usize) -> Vec<String> {
    let Some((chars, cell_of)) = line_chars(screen, abs) else {
        return Vec::new();
    };
    let Some(pos) = cell_of.iter().rposition(|&i| i <= x) else {
        return Vec::new();
    };
    let Some((s, e)) = word(&chars, pos) else {
        return Vec::new();
    };
    let here: String = chars[s..=e].iter().collect();
    let columns = screen.columns();
    // Morceaux d'avant : ce mot ouvre sa ligne (après le retrait) et la
    // ligne d'au-dessus est pleine.
    let mut before = Vec::new();
    let opens = chars[..s].iter().all(|&c| stops(c));
    if opens {
        let mut l = abs - 1;
        while before.len() < JOINS {
            let Some(t) = tail(screen, l) else { break };
            // Le morceau trouvé doit lui-même ouvrir sa ligne pour qu'on
            // remonte encore.
            let alone = line_chars(screen, l).is_some_and(|(c, _)| {
                c.iter().filter(|&&ch| !stops(ch)).count() == t.chars().count()
            });
            before.push(t);
            if !alone {
                break;
            }
            l -= 1;
        }
    }
    // Morceaux d'après : ce mot touche le bord droit.
    let mut after = Vec::new();
    if e + 1 == chars.len() && full(&chars, &cell_of, columns) {
        let mut l = abs + 1;
        while after.len() < JOINS {
            let Some((h, to_edge)) = head(screen, l) else {
                break;
            };
            after.push(h);
            if !to_edge {
                break;
            }
            l += 1;
        }
    }
    let mut out: Vec<String> = Vec::new();
    for b in (0..=before.len()).rev() {
        for a in (0..=after.len()).rev() {
            let mut joined = String::new();
            for part in before[..b].iter().rev() {
                joined.push_str(part);
            }
            joined.push_str(&here);
            for part in &after[..a] {
                joined.push_str(part);
            }
            let p = trim(&joined).to_string();
            if p.contains('/') && !p.contains("://") && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.chars().count()));
    out
}

/// Retire un suffixe `:ligne` ou `:ligne:colonne` (sortie de compilateur).
pub fn strip_position(path: &str) -> Option<&str> {
    let mut rest = path;
    for _ in 0..2 {
        let Some((head, tail)) = rest.rsplit_once(':') else {
            break;
        };
        if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
            break;
        }
        rest = head;
    }
    (rest.len() < path.len() && !rest.is_empty()).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Parser;

    fn screen(text: &str, lines: usize, cols: usize) -> Screen {
        let mut s = Screen::new(lines, cols, 100);
        Parser::new().feed(text.as_bytes(), &mut s);
        s
    }

    fn at(s: &Screen, x: usize, y: usize) -> Vec<String> {
        path_candidates(s, s.absolute_line_of_visible(y), x)
    }

    #[test]
    fn chemin_seul() {
        let s = screen("voir (src/app.rs:12:5), puis https://x.org/a et mot", 3, 60);
        assert_eq!(at(&s, 8, 0), vec!["src/app.rs:12:5".to_string()]);
        // Une adresse n'est pas un chemin, un mot sans « / » non plus.
        assert!(at(&s, 32, 0).is_empty());
        assert!(at(&s, 1, 0).is_empty());
        assert!(at(&s, 59, 0).is_empty());
    }

    #[test]
    fn repli_du_terminal() {
        // 20 colonnes : le chemin passe sur la ligne suivante.
        let s = screen("ls /home/user/projet/src/main.rs", 3, 20);
        let full = "/home/user/projet/src/main.rs".to_string();
        assert_eq!(at(&s, 5, 0).first(), Some(&full));
        assert_eq!(at(&s, 3, 1).first(), Some(&full));
    }

    #[test]
    fn retrait_du_programme() {
        // Le programme coupe au bord et remet deux espaces de retrait.
        let s = screen("- Lien : /home/u/aaaa\r\n  /bbbb/c.mp4 fin\r\n", 4, 21);
        let full = "/home/u/aaaa/bbbb/c.mp4".to_string();
        let first = at(&s, 12, 0);
        assert_eq!(first.first(), Some(&full));
        assert!(first.contains(&"/home/u/aaaa".to_string()));
        let second = at(&s, 4, 1);
        assert_eq!(second.first(), Some(&full));
        assert!(second.contains(&"/bbbb/c.mp4".to_string()));
        // Un mot qui ne touche pas le bord ne se recolle pas.
        let s = screen("/a/b\r\n/c/d\r\n", 3, 30);
        assert_eq!(at(&s, 1, 0), vec!["/a/b".to_string()]);
    }

    #[test]
    fn position_retiree() {
        assert_eq!(strip_position("src/app.rs:12:5"), Some("src/app.rs"));
        assert_eq!(strip_position("src/app.rs:12"), Some("src/app.rs"));
        assert_eq!(strip_position("src/app.rs"), None);
        assert_eq!(strip_position("a:b"), None);
    }
}
