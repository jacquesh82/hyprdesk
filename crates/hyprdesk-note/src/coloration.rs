//! Couleurs de l'éditeur : Markdown, et ce que la recherche a trouvé.

use std::ops::Range;

use hyprdesk_note::recherche;
use hyprdesk_note::texte::decouper;
use iced::advanced::text::Highlighter;
use iced::advanced::text::highlighter::Format;
use iced::{Color, Font, Theme, font};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reglages {
    pub markdown: bool,
    pub motif: String,
    /// L'occurrence courante : ligne et octets.
    pub courante: Option<(usize, Range<usize>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genre {
    Titre,
    Marque,
    Code,
    Gras,
    Lien,
    Citation,
    Trouve,
    Courant,
}

pub struct Coloration {
    r: Reglages,
    /// Pour chaque ligne vue : elle commence dans un bloc de code.
    dans_code: Vec<bool>,
    ligne: usize,
}

impl Highlighter for Coloration {
    type Settings = Reglages;
    type Highlight = Genre;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Genre)>;

    fn new(r: &Reglages) -> Self {
        Self {
            r: r.clone(),
            dans_code: vec![false],
            ligne: 0,
        }
    }

    fn update(&mut self, r: &Reglages) {
        *self = Self::new(r);
    }

    fn change_line(&mut self, ligne: usize) {
        if ligne < self.ligne {
            self.ligne = ligne;
            self.dans_code.truncate(ligne + 1);
        }
    }

    fn highlight_line(&mut self, l: &str) -> Self::Iterator<'_> {
        let n = self.ligne;
        self.ligne += 1;
        let code = self.dans_code.get(n).copied().unwrap_or(false);
        let mut out = Vec::new();
        let mut suite = code;
        if self.r.markdown {
            let cloture = l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~");
            suite = code != cloture;
            if code || cloture {
                out.push((0..l.len(), Genre::Code));
            } else {
                markdown(l, &mut out);
            }
        }
        self.dans_code.truncate(n + 1);
        self.dans_code.push(suite);
        for r in recherche::occurrences(l, &self.r.motif) {
            let courant = self.r.courante.as_ref() == Some(&(n, r.clone()));
            out.push((
                r,
                if courant {
                    Genre::Courant
                } else {
                    Genre::Trouve
                },
            ));
        }
        out.into_iter()
    }

    fn current_line(&self) -> usize {
        self.ligne
    }
}

fn markdown(l: &str, out: &mut Vec<(Range<usize>, Genre)>) {
    let (retrait, marque, _) = decouper(l);
    if marque.starts_with('#') {
        out.push((0..l.len(), Genre::Titre));
        return;
    }
    if marque == "> " {
        out.push((0..l.len(), Genre::Citation));
        return;
    }
    let debut = retrait.len() + marque.len();
    if !marque.is_empty() {
        out.push((retrait.len()..debut, Genre::Marque));
    }
    let mut i = debut;
    while i < l.len() {
        let reste = &l[i..];
        let bout = if let Some(r) = reste.strip_prefix("**") {
            r.find("**")
                .filter(|n| *n > 0)
                .map(|n| (n + 4, Genre::Gras))
        } else if let Some(r) = reste.strip_prefix('`') {
            r.find('`').map(|n| (n + 2, Genre::Code))
        } else if reste.starts_with('[') {
            reste
                .find("](")
                .and_then(|m| Some((m + reste[m..].find(')')? + 1, Genre::Lien)))
        } else {
            None
        };
        match bout {
            Some((n, g)) => {
                out.push((i..i + n, g));
                i += n;
            }
            None => i += reste.chars().next().map_or(1, char::len_utf8),
        }
    }
}

pub fn format(g: &Genre, theme: &Theme) -> Format<Font> {
    let p = theme.palette();
    let pale = Color { a: 0.65, ..p.text };
    let gras = Font {
        weight: font::Weight::Bold,
        ..Font::with_name("Mindlog")
    };
    let (color, font) = match g {
        Genre::Titre => (p.primary, Some(gras)),
        Genre::Marque | Genre::Lien => (p.primary, None),
        Genre::Code => (p.success, Some(Font::MONOSPACE)),
        Genre::Gras => (p.text, Some(gras)),
        Genre::Citation => (pale, None),
        Genre::Trouve => (p.warning, None),
        Genre::Courant => (p.danger, Some(gras)),
    };
    Format {
        color: Some(color),
        font,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(h: &mut Coloration, l: &str) -> Vec<(String, Genre)> {
        h.highlight_line(l)
            .map(|(r, g)| (l[r].to_string(), g))
            .collect()
    }

    #[test]
    fn lignes_de_markdown() {
        let mut h = Coloration::new(&Reglages {
            markdown: true,
            ..Default::default()
        });
        assert_eq!(c(&mut h, "# Été"), [("# Été".into(), Genre::Titre)]);
        assert_eq!(
            c(&mut h, "- é **gras** `code` [a](b) fin"),
            [
                ("- ".into(), Genre::Marque),
                ("**gras**".into(), Genre::Gras),
                ("`code`".into(), Genre::Code),
                ("[a](b)".into(), Genre::Lien)
            ]
        );
        assert!(c(&mut h, "** seul [x ` **").len() <= 1);
        // Un bloc de code court sur plusieurs lignes, puis se referme.
        assert_eq!(c(&mut h, "```rust")[0].1, Genre::Code);
        assert_eq!(c(&mut h, "# pas un titre")[0].1, Genre::Code);
        c(&mut h, "```");
        assert_eq!(c(&mut h, "# titre")[0].1, Genre::Titre);
        // Revenir en arrière reprend l'état de la ligne.
        h.change_line(4);
        assert_eq!(h.current_line(), 4);
        assert_eq!(c(&mut h, "# pas un titre")[0].1, Genre::Code);
    }

    #[test]
    fn mots_trouves() {
        let mut h = Coloration::new(&Reglages {
            motif: "ete".into(),
            courante: Some((1, 0..5)),
            ..Default::default()
        });
        assert_eq!(c(&mut h, "# été"), [("été".into(), Genre::Trouve)]);
        assert_eq!(c(&mut h, "été"), [("été".into(), Genre::Courant)]);
    }
}
