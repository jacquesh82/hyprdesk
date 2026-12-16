//! Recherche dans un écran et son historique (MLG-453).
//!
//! Les lignes renvoyées par le bord droit sont recollées : un mot coupé en
//! deux par la largeur du terminal se trouve quand même.

use hyprterm_vt::Screen;
use hyprterm_vt::line::cell_text;
use hyprterm_vt::selection::Point;
use regex::{Regex, RegexBuilder};

/// Résultats gardés ; au-delà, la recherche s'arrête.
pub const MAX_MATCHES: usize = 10_000;

/// Un résultat : première et dernière cellule (comprises).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub start: Point,
    pub end: Point,
}

impl Match {
    /// Colonnes du résultat sur la ligne `y` (`start..end`).
    pub fn columns_in(&self, y: i64, columns: usize) -> Option<(usize, usize)> {
        if y < self.start.y || y > self.end.y {
            return None;
        }
        let a = if y == self.start.y { self.start.x } else { 0 };
        let b = if y == self.end.y {
            self.end.x + 1
        } else {
            columns
        };
        Some((a, b.min(columns)))
    }
}

/// Le motif cherché. Sans `case`, la casse compte seulement si le texte a
/// une majuscule.
pub fn pattern(text: &str, regex: bool, case: bool) -> Result<Regex, String> {
    let source = if regex {
        text.to_owned()
    } else {
        regex::escape(text)
    };
    let sensitive = case || text.chars().any(char::is_uppercase);
    RegexBuilder::new(&source)
        .case_insensitive(!sensitive)
        .size_limit(1 << 20)
        .build()
        .map_err(|e| {
            let text = e.to_string();
            text.lines().last().unwrap_or("").trim().to_owned()
        })
}

/// Texte d'une ligne logique et cellule de chaque octet.
struct Logical {
    text: String,
    cells: Vec<Point>,
}

/// Ligne logique qui commence à la ligne absolue `y` ; rend la suivante.
fn logical(screen: &Screen, mut y: i64) -> (Logical, i64) {
    let mut l = Logical {
        text: String::new(),
        cells: Vec::new(),
    };
    let mut chars = Vec::new();
    // Une ligne sans fin (sortie binaire) est coupée.
    for _ in 0..1000 {
        let Some(row) = screen.absolute_line(y) else {
            break;
        };
        for (x, c) in row.iter().enumerate() {
            if !c.is_char_start() {
                continue;
            }
            cell_text(c, &screen.store.text, &mut chars);
            let at = Point { y, x };
            let mut push = |ch: char| {
                l.text.push(ch);
                l.cells.extend(std::iter::repeat_n(at, ch.len_utf8()));
            };
            match chars.first() {
                None | Some(0) | Some(9) => push(' '),
                Some(_) => chars
                    .iter()
                    .filter_map(|&c| char::from_u32(c))
                    .for_each(push),
            }
        }
        let wraps = screen.absolute_line_wraps(y);
        y += 1;
        if !wraps {
            break;
        }
    }
    let kept = l.text.trim_end().len();
    l.text.truncate(kept);
    l.cells.truncate(kept);
    (l, y)
}

/// Première et dernière lignes absolues.
fn extent(screen: &Screen) -> (i64, i64) {
    let count = screen.history.count();
    let total = screen.absolute_line_of_visible(0) + screen.scrolled_by.min(count) as i64;
    (total - count as i64, total + screen.lines() as i64)
}

/// Tous les résultats, du plus ancien au plus récent.
pub fn find_all(screen: &Screen, re: &Regex) -> Vec<Match> {
    let (first, end) = extent(screen);
    let mut out = Vec::new();
    let mut y = first;
    while y < end {
        let (l, next) = logical(screen, y);
        for m in re.find_iter(&l.text).filter(|m| !m.is_empty()) {
            out.push(Match {
                start: l.cells[m.start()],
                end: l.cells[m.end() - 1],
            });
            if out.len() >= MAX_MATCHES {
                return out;
            }
        }
        y = next;
    }
    out
}

/// Le texte reconnu par `re` sous la cellule `at`.
pub fn match_at(screen: &Screen, re: &Regex, at: Point) -> Option<String> {
    let mut y = at.y;
    while screen.absolute_line_is_continued(y) && at.y - y < 100 {
        y -= 1;
    }
    let (l, _) = logical(screen, y);
    re.find_iter(&l.text)
        .filter(|m| !m.is_empty())
        .find(|m| l.cells[m.start()] <= at && at <= l.cells[m.end() - 1])
        .map(|m| m.as_str().to_owned())
}

/// Lignes à remonter pour voir `y` au milieu de l'écran ; inchangé si la
/// ligne est déjà visible.
pub fn scroll_to(screen: &Screen, y: i64) -> usize {
    let top = screen.absolute_line_of_visible(0);
    if (top..top + screen.lines() as i64).contains(&y) {
        return screen.scrolled_by;
    }
    let (_, end) = extent(screen);
    let total = end - screen.lines() as i64;
    (total - y + screen.lines() as i64 / 2).clamp(0, screen.history.count() as i64) as usize
}

/// Les `lines` dernières lignes logiques non vides en bas (0 : l'écran
/// visible), pour les plugins et la commande à distance.
pub fn text(screen: &Screen, lines: usize) -> String {
    let (first, end) = extent(screen);
    let mut y = if lines == 0 {
        screen.absolute_line_of_visible(0)
    } else {
        (end - lines as i64 - screen.lines() as i64).max(first)
    };
    let mut out = Vec::new();
    while y < end {
        let (l, next) = logical(screen, y);
        out.push(l.text);
        y = next;
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    if lines > 0 && out.len() > lines {
        out.drain(..out.len() - lines);
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprterm_vt::Parser;

    fn screen(text: &str, lines: usize, cols: usize) -> Screen {
        let mut s = Screen::new(lines, cols, 100);
        Parser::new().feed(text.as_bytes(), &mut s);
        s
    }

    fn texts(s: &Screen, q: &str, regex: bool) -> Vec<((i64, usize), (i64, usize))> {
        find_all(s, &pattern(q, regex, false).unwrap())
            .iter()
            .map(|m| ((m.start.y, m.start.x), (m.end.y, m.end.x)))
            .collect()
    }

    #[test]
    fn historique_et_lignes_coupees() {
        let s = screen("erreur un\r\nrien\r\nabcdefgErreur\r\nfin\r\n", 2, 10);
        assert_eq!(s.history.count(), 4);
        assert_eq!(
            texts(&s, "erreur", false),
            [((0, 0), (0, 5)), ((2, 7), (3, 2))]
        );
        // Une majuscule rend la recherche sensible à la casse.
        assert_eq!(texts(&s, "Erreur", false), [((2, 7), (3, 2))]);
        assert_eq!(texts(&s, "^f.n$", true), [((4, 0), (4, 2))]);
        assert!(texts(&s, ".", false).is_empty());
        assert!(pattern("(", true, false).is_err());
        let m = find_all(&s, &pattern("Erreur", false, false).unwrap())[0];
        assert_eq!(m.columns_in(2, 10), Some((7, 10)));
        assert_eq!(m.columns_in(3, 10), Some((0, 3)));
        assert_eq!(m.columns_in(4, 10), None);
    }

    #[test]
    fn caracteres_larges_et_motif_sous_la_souris() {
        let s = screen("日本 été a1b2c3d", 2, 30);
        assert_eq!(texts(&s, "été", false), [((0, 5), (0, 7))]);
        let re = pattern(r"\b[0-9a-f]{7}\b", true, true).unwrap();
        let at = |x| match_at(&s, &re, Point { y: 0, x });
        assert_eq!(at(12).as_deref(), Some("a1b2c3d"));
        assert_eq!(at(3), None);
    }

    #[test]
    fn vue_amenee_au_resultat() {
        let mut s = screen(
            &(0..50).map(|i| format!("l{i}\r\n")).collect::<String>(),
            10,
            20,
        );
        let m = find_all(&s, &pattern("l5", false, false).unwrap())[0];
        assert_eq!(m.start.y, 5);
        s.scrolled_by = scroll_to(&s, m.start.y);
        let top = s.absolute_line_of_visible(0);
        assert!((top..top + 10).contains(&5), "{top}");
        // Déjà visible : rien ne bouge.
        assert_eq!(scroll_to(&s, 6), s.scrolled_by);
        s.scrolled_by = 0;
        assert!(text(&s, 0).ends_with("l49"));
        assert_eq!(text(&s, 2), "l48\nl49");
    }
}
