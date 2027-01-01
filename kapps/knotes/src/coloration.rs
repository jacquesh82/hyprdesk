//! Couleurs de l'éditeur : Markdown, formats de données (JSON, YAML, XML,
//! INI, TOML : [`hyprdesk_note::syntaxe`]), et ce que la recherche a trouvé.

use std::ops::Range;

use hyprdesk_note::recherche;
use hyprdesk_note::syntaxe::{self, Etat, Jeton, Langage};
use hyprdesk_note::texte::decouper;
use iced::advanced::text::Highlighter;
use iced::advanced::text::highlighter::Format;
use iced::{Color, Font, Theme, font};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reglages {
    pub langage: Langage,
    pub motif: String,
    /// L'occurrence courante : ligne et octets.
    pub courante: Option<(usize, Range<usize>)>,
    /// Couleurs de syntaxe prises au thème du bureau ; sans elles, tirées
    /// des six couleurs d'iced. Dans les réglages : un thème qui change
    /// recolore la note.
    pub couleurs: Option<Couleurs>,
}

/// Une couleur par genre de jeton, en RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Couleurs {
    pub cle: [u8; 3],
    pub chaine: [u8; 3],
    pub nombre: [u8; 3],
    pub mot: [u8; 3],
    pub attribut: [u8; 3],
    pub section: [u8; 3],
    pub commentaire: [u8; 3],
    pub marque: [u8; 3],
}

impl Couleurs {
    pub fn couleur(&self, j: Jeton) -> [u8; 3] {
        match j {
            Jeton::Cle | Jeton::Balise => self.cle,
            Jeton::Chaine => self.chaine,
            Jeton::Nombre => self.nombre,
            Jeton::Mot => self.mot,
            Jeton::Attribut => self.attribut,
            Jeton::Section => self.section,
            Jeton::Commentaire => self.commentaire,
            Jeton::Marque => self.marque,
        }
    }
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
    Syntaxe(Jeton),
    /// Un jeton, dans la couleur que le thème lui donne.
    Teinte(Jeton, [u8; 3]),
}

pub struct Coloration {
    r: Reglages,
    /// Pour chaque ligne vue : l'état où elle commence (bloc de code,
    /// commentaire XML…).
    etats: Vec<Etat>,
    ligne: usize,
}

impl Highlighter for Coloration {
    type Settings = Reglages;
    type Highlight = Genre;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Genre)>;

    fn new(r: &Reglages) -> Self {
        Self {
            r: r.clone(),
            etats: vec![Etat::Rien],
            ligne: 0,
        }
    }

    fn update(&mut self, r: &Reglages) {
        *self = Self::new(r);
    }

    fn change_line(&mut self, ligne: usize) {
        if ligne < self.ligne {
            self.ligne = ligne;
            self.etats.truncate(ligne + 1);
        }
    }

    fn highlight_line(&mut self, l: &str) -> Self::Iterator<'_> {
        let n = self.ligne;
        self.ligne += 1;
        let etat = self.etats.get(n).copied().unwrap_or_default();
        let mut out = Vec::new();
        let suite = match self.r.langage {
            Langage::Markdown => {
                let code = etat == Etat::CodeMarkdown;
                let cloture =
                    l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~");
                if code || cloture {
                    out.push((0..l.len(), Genre::Code));
                } else {
                    markdown(l, &mut out);
                }
                if code != cloture {
                    Etat::CodeMarkdown
                } else {
                    Etat::Rien
                }
            }
            langage => {
                let mut jetons = Vec::new();
                let suite = syntaxe::ligne(langage, etat, l, &mut jetons);
                let c = self.r.couleurs;
                out.extend(jetons.into_iter().map(|(r, j)| {
                    let g = match &c {
                        Some(c) => Genre::Teinte(j, c.couleur(j)),
                        None => Genre::Syntaxe(j),
                    };
                    (r, g)
                }));
                suite
            }
        };
        self.etats.truncate(n + 1);
        self.etats.push(suite);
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
    // Entre deux couleurs du thème.
    let entre = |a: Color, b: Color, t: f32| Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: 1.0,
    };
    let (color, font) = match g {
        Genre::Titre => (p.primary, Some(gras)),
        Genre::Marque | Genre::Lien => (p.primary, None),
        Genre::Code => (p.success, Some(Font::MONOSPACE)),
        Genre::Gras => (p.text, Some(gras)),
        Genre::Citation => (pale, None),
        Genre::Trouve => (p.warning, None),
        Genre::Courant => (p.danger, Some(gras)),
        Genre::Teinte(j, [r, g, b]) => (
            Color::from_rgb8(*r, *g, *b),
            (*j == Jeton::Section).then(gras_fixe),
        ),
        Genre::Syntaxe(j) => match j {
            Jeton::Cle | Jeton::Balise => (p.primary, None),
            Jeton::Section => (p.primary, Some(gras_fixe())),
            Jeton::Chaine => (p.success, None),
            Jeton::Nombre | Jeton::Mot => (entre(p.danger, p.primary, 0.45), None),
            Jeton::Attribut => (entre(p.primary, p.success, 0.5), None),
            Jeton::Commentaire => (Color { a: 0.5, ..p.text }, None),
            Jeton::Marque => (entre(p.text, p.primary, 0.5), None),
        },
    };
    Format {
        color: Some(color),
        font,
    }
}

/// Chasse fixe grasse, pour les sections : les formats de données se lisent
/// en chasse fixe.
fn gras_fixe() -> Font {
    Font {
        weight: font::Weight::Bold,
        ..Font::MONOSPACE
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
    fn couleurs_du_theme() {
        let couleurs = Couleurs {
            cle: [1, 1, 1],
            chaine: [2, 2, 2],
            nombre: [3, 3, 3],
            mot: [4, 4, 4],
            attribut: [5, 5, 5],
            section: [6, 6, 6],
            commentaire: [7, 7, 7],
            marque: [8, 8, 8],
        };
        let mut h = Coloration::new(&Reglages {
            langage: Langage::Json,
            couleurs: Some(couleurs),
            ..Default::default()
        });
        assert_eq!(
            c(&mut h, r#"{"a": "b", "n": 3, "v": null}"#),
            [
                (r#""a""#.into(), Genre::Teinte(Jeton::Cle, [1, 1, 1])),
                (r#""b""#.into(), Genre::Teinte(Jeton::Chaine, [2, 2, 2])),
                (r#""n""#.into(), Genre::Teinte(Jeton::Cle, [1, 1, 1])),
                ("3".into(), Genre::Teinte(Jeton::Nombre, [3, 3, 3])),
                (r#""v""#.into(), Genre::Teinte(Jeton::Cle, [1, 1, 1])),
                ("null".into(), Genre::Teinte(Jeton::Mot, [4, 4, 4])),
            ]
        );
        let f = format(&Genre::Teinte(Jeton::Chaine, [2, 2, 2]), &Theme::Dark);
        assert_eq!(f.color, Some(Color::from_rgb8(2, 2, 2)));
    }

    #[test]
    fn lignes_de_markdown() {
        let mut h = Coloration::new(&Reglages {
            langage: Langage::Markdown,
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
    fn formats_de_donnees() {
        let mut h = Coloration::new(&Reglages {
            langage: Langage::Xml,
            motif: "b".into(),
            ..Default::default()
        });
        assert_eq!(
            c(&mut h, "<!-- a"),
            [("<!-- a".into(), Genre::Syntaxe(Jeton::Commentaire))]
        );
        // L'état passe à la ligne suivante, et la recherche colore par-dessus.
        assert_eq!(
            c(&mut h, "b -->"),
            [
                ("b -->".into(), Genre::Syntaxe(Jeton::Commentaire)),
                ("b".into(), Genre::Trouve)
            ]
        );
        h.change_line(1);
        assert_eq!(c(&mut h, "x")[0].1, Genre::Syntaxe(Jeton::Commentaire));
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
