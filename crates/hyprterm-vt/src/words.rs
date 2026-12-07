//! Mots de l'écran, pour la complétion (MLG-573) : le mot sous une cellule
//! (Ctrl+clic), le mot en cours de frappe avant le curseur, et les mots déjà
//! affichés qui le prolongent.
//!
//! Un « mot » est ici une suite sans espace, comme un argument du shell
//! (`src/app.rs`, `origin/main`, `--color=auto`), débarrassée de la
//! ponctuation qui l'entoure dans une phrase ou une sortie de commande.

use crate::line;
use crate::screen::Screen;

/// Longueur maximale d'un mot proposé.
const MAX_WORD: usize = 200;

/// Ce qui ouvre un mot sans en faire partie.
fn opens(c: char) -> bool {
    matches!(
        c,
        '\'' | '"' | '`' | '(' | '[' | '{' | '<' | '«' | '“' | '‘'
    )
}

/// Ce qui ferme un mot sans en faire partie.
fn closes(c: char) -> bool {
    matches!(
        c,
        '\'' | '"'
            | '`'
            | ')'
            | ']'
            | '}'
            | '>'
            | '»'
            | '”'
            | '’'
            | ','
            | ';'
            | ':'
            | '.'
            | '!'
            | '?'
    )
}

/// Ce qui sépare deux mots dans une ligne de commande, en plus de l'espace.
fn separates(c: char) -> bool {
    matches!(
        c,
        '\'' | '"' | '`' | '=' | ';' | '|' | '&' | '(' | ')' | '<' | '>'
    )
}

/// Fin d'une invite ou d'une commande : ce qui suit est un nom de commande.
fn starts_command(c: char) -> bool {
    matches!(
        c,
        '$' | '#' | '%' | '>' | '❯' | '➜' | '»' | 'λ' | '|' | '&' | ';' | '('
    )
}

/// Caractères d'une ligne, et la cellule de chacun.
fn line_chars(screen: &Screen, abs: i64) -> Option<(Vec<char>, Vec<usize>)> {
    let cells = screen.absolute_line(abs)?;
    let mut chars = Vec::with_capacity(cells.len());
    let mut cell_of = Vec::with_capacity(cells.len());
    let mut lc = Vec::new();
    for (i, cell) in cells.iter().enumerate() {
        if !cell.is_char_start() {
            continue;
        }
        line::cell_text(cell, &screen.store.text, &mut lc);
        match lc.first() {
            None | Some(0) | Some(9) => {
                chars.push(' ');
                cell_of.push(i);
            }
            Some(_) => {
                for c in lc.iter().filter_map(|&c| char::from_u32(c)) {
                    chars.push(c);
                    cell_of.push(i);
                }
            }
        }
    }
    Some((chars, cell_of))
}

/// Un mot sans la ponctuation qui l'entoure ; vide s'il n'en reste rien.
pub fn trim_word(word: &str) -> &str {
    let mut w = word.trim_start_matches(opens);
    // « ./x » et « ../x » gardent leurs points, « fin. » perd le sien.
    while let Some(c) = w.chars().next_back() {
        if !closes(c) || w.chars().all(|c| c == '.') {
            break;
        }
        w = &w[..w.len() - c.len_utf8()];
    }
    w
}

/// Mot sous la cellule `x` de la ligne absolue `abs`.
pub fn word_at(screen: &Screen, abs: i64, x: usize) -> Option<String> {
    let (chars, cell_of) = line_chars(screen, abs)?;
    let pos = cell_of.iter().rposition(|&i| i <= x)?;
    if chars[pos].is_whitespace() {
        return None;
    }
    let mut s = pos;
    while s > 0 && !chars[s - 1].is_whitespace() {
        s -= 1;
    }
    let mut e = pos;
    while e + 1 < chars.len() && !chars[e + 1].is_whitespace() {
        e += 1;
    }
    let raw: String = chars[s..=e].iter().collect();
    let word = trim_word(&raw);
    (!word.is_empty() && word.chars().count() <= MAX_WORD && !word.chars().any(char::is_control))
        .then(|| word.to_owned())
}

/// Le mot en cours de frappe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typing {
    /// Ce qui est déjà tapé du mot, juste avant le curseur (peut être vide).
    pub prefix: String,
    /// Le mot est en position de commande (début de ligne, après `|`…).
    pub command: bool,
}

/// Ligne absolue du curseur.
fn cursor_line(screen: &Screen) -> i64 {
    screen.absolute_line_of_visible(screen.cursor.y)
        + screen.scrolled_by.min(screen.history.count()) as i64
}

/// Mot juste avant le curseur, sur l'écran tel qu'il est. Une ligne qui
/// déborde sur plusieurs rangées est lue d'un seul tenant.
pub fn typing(screen: &Screen) -> Typing {
    let abs = cursor_line(screen);
    let mut before: Vec<char> = Vec::new();
    if let Some((chars, cell_of)) = line_chars(screen, abs) {
        let n = cell_of.partition_point(|&i| i < screen.cursor.x);
        before.extend(&chars[..n]);
    }
    // Rangées précédentes de la même ligne (au plus quelques-unes).
    let mut y = abs;
    for _ in 0..8 {
        if !screen.absolute_line_is_continued(y) {
            break;
        }
        y -= 1;
        let Some((mut chars, _)) = line_chars(screen, y) else {
            break;
        };
        chars.extend(before);
        before = chars;
    }
    let start = before
        .iter()
        .rposition(|&c| c.is_whitespace() || separates(c))
        .map_or(0, |i| i + 1);
    let prefix: String = before[start..].iter().collect();
    let command = match before[..start].iter().rev().find(|c| !c.is_whitespace()) {
        None => true,
        Some(&c) => starts_command(c),
    };
    Typing { prefix, command }
}

/// Rangées qu'une ligne de commande peut occuper avant qu'on renonce.
const MAX_COMMAND_ROWS: i64 = 12;

/// Ligne de commande en cours de saisie, du début marqué par le shell
/// (OSC 133 ; B) au curseur, rangées repliées jointes. `None` sans marque,
/// si du texte suit le curseur (curseur au milieu de la ligne, suggestion
/// du shell lui-même, invite de droite), ou si la commande tient sur
/// plusieurs lignes (invite secondaire).
pub fn command_line(screen: &Screen) -> Option<String> {
    let (start, x0) = screen.input_start()?;
    let end = cursor_line(screen);
    if screen.scrolled_by != 0 || end < start || end - start >= MAX_COMMAND_ROWS {
        return None;
    }
    if end == start && screen.cursor.x < x0 {
        return None;
    }
    let mut out = String::new();
    for y in start..=end {
        let (chars, cell_of) = line_chars(screen, y)?;
        let from = if y == start {
            cell_of.partition_point(|&i| i < x0)
        } else {
            0
        };
        if y == end {
            let to = cell_of.partition_point(|&i| i < screen.cursor.x);
            if chars[to..].iter().any(|c| !c.is_whitespace()) {
                return None;
            }
            out.extend(&chars[from.min(to)..to]);
        } else {
            // Une rangée qui ne se poursuit pas : commande sur plusieurs
            // lignes.
            if !screen.absolute_line_wraps(y) {
                return None;
            }
            out.extend(&chars[from..]);
        }
    }
    Some(out)
}

/// Formes d'un mot brut de l'écran : le mot débarrassé de sa ponctuation,
/// ses morceaux entre séparateurs (`clé=valeur`, `"cité"`), et ce qui
/// précède `:ligne:colonne` d'un message de compilateur.
fn forms(raw: &str, mut f: impl FnMut(&str)) {
    let whole = trim_word(raw);
    if whole.is_empty() {
        return;
    }
    f(whole);
    if whole.contains(|c| separates(c) || matches!(c, '[' | ']' | '{' | '}' | ',')) {
        for part in whole.split(|c| separates(c) || matches!(c, '[' | ']' | '{' | '}' | ',')) {
            let part = trim_word(part);
            if !part.is_empty() && part != whole {
                f(part);
            }
        }
    }
    if let Some((head, tail)) = whole.split_once(':')
        && !head.is_empty()
        && tail.starts_with(|c: char| c.is_ascii_digit())
    {
        f(head);
    }
}

/// Mots déjà affichés qui prolongent `prefix` (sans tenir compte de la
/// casse), les plus proches du curseur d'abord, sans doublon : l'écran puis
/// l'historique, sur `max_lines` lignes, au plus `limit` mots. Un préfixe
/// vide rend les mots les plus récents.
pub fn matching(screen: &Screen, prefix: &str, max_lines: usize, limit: usize) -> Vec<String> {
    let want = prefix.to_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let abs = cursor_line(screen);
    let mut line = String::new();
    for y in (abs - max_lines as i64..=abs).rev() {
        if out.len() >= limit {
            break;
        }
        let Some((chars, _)) = line_chars(screen, y) else {
            // Plus haut que l'historique.
            if y < abs {
                break;
            }
            continue;
        };
        line.clear();
        line.extend(chars);
        // Dans la ligne : de droite à gauche, le plus proche d'abord.
        for raw in line.split_whitespace().rev() {
            forms(raw, |w| {
                if out.len() < limit
                    && w.len() > prefix.len()
                    && w.chars().count() <= MAX_WORD
                    && w.chars().count() >= 2
                    && !w.chars().any(char::is_control)
                    // Pas la fin d'une invite (« moi@poste:~$ »).
                    && !w.ends_with(starts_command)
                    && (w.starts_with(prefix) || w.to_lowercase().starts_with(&want))
                    && seen.insert(w.to_owned())
                {
                    out.push(w.to_owned());
                }
            });
        }
    }
    out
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

    fn at(s: &Screen, x: usize, y: usize) -> Option<String> {
        word_at(s, s.absolute_line_of_visible(y), x)
    }

    #[test]
    fn mot_sous_la_cellule() {
        let s = screen("voir (src/app.rs:12:5), puis \"origin/main\".", 3, 60);
        assert_eq!(at(&s, 0, 0).as_deref(), Some("voir"));
        assert_eq!(at(&s, 4, 0), None);
        assert_eq!(at(&s, 8, 0).as_deref(), Some("src/app.rs:12:5"));
        assert_eq!(at(&s, 35, 0).as_deref(), Some("origin/main"));
        // Hors du texte, ligne vide.
        assert_eq!(at(&s, 59, 0), None);
        assert_eq!(at(&s, 0, 1), None);
    }

    #[test]
    fn ponctuation_retirée() {
        assert_eq!(trim_word("'été',"), "été");
        assert_eq!(trim_word("./x"), "./x");
        assert_eq!(trim_word(".."), "..");
        assert_eq!(trim_word("fin."), "fin");
        assert_eq!(trim_word("--color=auto"), "--color=auto");
        assert_eq!(trim_word("\"\""), "");
    }

    #[test]
    fn caractères_larges() {
        let s = screen("日本語 mot", 2, 20);
        assert_eq!(at(&s, 1, 0).as_deref(), Some("日本語"));
        assert_eq!(at(&s, 5, 0).as_deref(), Some("日本語"));
        assert_eq!(at(&s, 7, 0).as_deref(), Some("mot"));
    }

    #[test]
    fn mot_en_cours() {
        let t = |text: &str| typing(&screen(text, 4, 40));
        assert_eq!(
            t("moi@poste ~ $ gi"),
            Typing {
                prefix: "gi".into(),
                command: true
            }
        );
        assert_eq!(
            t("$ git chec"),
            Typing {
                prefix: "chec".into(),
                command: false
            }
        );
        assert!(t("$ ls | gr").command);
        assert_eq!(t("$ git ").prefix, "");
        assert_eq!(t("$ make --file=sr").prefix, "sr");
        assert_eq!(t("$ cat \"Mes").prefix, "Mes");
        assert!(t("").command);
    }

    #[test]
    fn mot_en_cours_au_milieu_et_sur_deux_rangées() {
        // Curseur revenu en arrière : seul ce qui le précède compte.
        let s = screen("$ cat fichier\x1b[4D", 2, 40);
        assert_eq!(typing(&s).prefix, "fic");
        // La ligne déborde : le mot continue sur la rangée suivante.
        let s = screen("$ cat un/long/chem", 3, 10);
        assert_eq!(typing(&s).prefix, "un/long/chem");
    }

    #[test]
    fn mots_déjà_affichés() {
        let s = screen(
            "  feature/login\r\n  feature/paiement\r\nerreur: src/Feature.rs:3:1\r\n$ git checkout fea",
            6,
            60,
        );
        assert_eq!(
            matching(&s, "fea", 100, 10),
            ["feature/paiement", "feature/login"]
        );
        // Sans tenir compte de la casse, et sans « :ligne:colonne ».
        assert_eq!(
            matching(&s, "src/f", 100, 10),
            ["src/Feature.rs:3:1", "src/Feature.rs"]
        );
        assert_eq!(matching(&s, "fea", 100, 1), ["feature/paiement"]);
        assert!(matching(&s, "absent", 100, 10).is_empty());
        // Préfixe vide : les plus récents, le mot en cours compris.
        assert_eq!(matching(&s, "", 100, 3), ["fea", "checkout", "git"]);
        // L'invite n'est pas un mot.
        let s = screen("moi@poste:~$ ls\r\nmoi@poste:~$ mo", 4, 40);
        assert!(matching(&s, "mo", 100, 10).is_empty());
    }

    #[test]
    fn ligne_de_commande() {
        const A: &str = "\x1b]133;A\x07";
        const B: &str = "\x1b]133;B\x07";
        let line = |text: &str, cols| command_line(&screen(text, 4, cols));
        // Sans marque du shell : inconnue.
        assert_eq!(line("$ git st", 40), None);
        assert_eq!(
            line(&format!("{A}moi ~ $ {B}git st"), 40).as_deref(),
            Some("git st")
        );
        // L'espace finale compte, la ligne vide aussi.
        assert_eq!(line(&format!("{A}$ {B}git "), 40).as_deref(), Some("git "));
        assert_eq!(line(&format!("{A}$ {B}"), 40).as_deref(), Some(""));
        // Invite sur deux lignes, commande repliée sur deux rangées.
        assert_eq!(
            line(&format!("{A}~/projet\r\n> {B}cargo build --release"), 12).as_deref(),
            Some("cargo build --release")
        );
        // Du texte après le curseur : on ne propose rien.
        assert_eq!(line(&format!("{A}$ {B}git status\x1b[3D"), 40), None);
        // La commande est partie.
        assert_eq!(line(&format!("{A}$ {B}ls\x1b]133;C\x07\r\n"), 40), None);
        // Invite secondaire : commande sur plusieurs lignes.
        assert_eq!(line(&format!("{A}$ {B}for i in a\r\n> do"), 40), None);
    }

    #[test]
    fn mots_de_l_historique() {
        let mut text = String::from("ancien-mot\r\n");
        for i in 0..10 {
            text.push_str(&format!("ligne {i}\r\n"));
        }
        text.push_str("$ anc");
        let s = screen(&text, 4, 30);
        assert_eq!(matching(&s, "anc", 100, 10), ["ancien-mot"]);
        assert!(matching(&s, "anc", 5, 10).is_empty());
    }

    #[test]
    fn morceaux_d_un_mot() {
        let s = screen("export CHEMIN=/opt/outils/bin \"cité-entier\"\r\n$ ", 3, 60);
        assert_eq!(matching(&s, "/opt", 10, 10), ["/opt/outils/bin"]);
        assert_eq!(matching(&s, "cit", 10, 10), ["cité-entier"]);
    }
}
