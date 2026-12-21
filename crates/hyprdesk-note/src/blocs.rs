//! Un document Markdown en blocs : ce qu'on copie d'un geste (NOTE.29,
//! MLG-741) et le plan des titres (NOTE.30, MLG-742).
//!
//! Les étendues sont en octets du texte d'origine : copier un bloc rend le
//! Markdown tel qu'il est écrit, sauf un bloc de code, qui rend son code.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genre {
    Titre(u8),
    Code,
    Autre,
}

/// Un bloc de premier niveau.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bloc {
    /// Du début de sa première ligne à sa fin, sans les lignes vides.
    pub octets: Range<usize>,
    /// Sa première ligne, comptée de zéro.
    pub ligne: usize,
    pub genre: Genre,
    /// Le code d'un bloc de code, sans ses barrières ni son retrait.
    code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Titre {
    pub niveau: u8,
    pub texte: String,
    pub ligne: usize,
    /// Le bloc de premier niveau qui le contient.
    pub bloc: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    pub blocs: Vec<Bloc>,
    pub titres: Vec<Titre>,
    /// Définitions de liens (`[a]: https://…`) : un bloc lu à part en a
    /// besoin pour ses liens.
    pub definitions: String,
}

/// Les extensions de l'aperçu d'iced (`iced::widget::markdown`).
fn options() -> Options {
    Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
        | Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
}

impl Document {
    pub fn lire(texte: &str) -> Self {
        let parser = Parser::new_ext(texte, options());
        let mut defs: Vec<Range<usize>> = parser
            .reference_definitions()
            .iter()
            .map(|(_, d)| d.span.clone())
            .collect();
        defs.sort_by_key(|r| r.start);
        let definitions = defs
            .into_iter()
            .map(|r| texte[r].trim_end())
            .collect::<Vec<_>>()
            .join("\n");
        let mut doc = Self {
            definitions,
            ..Self::default()
        };
        let mut lignes = Lignes::new(texte);
        let mut profondeur = 0usize;
        let mut titre: Option<Titre> = None;
        for (e, r) in parser.into_offset_iter() {
            if profondeur == 0 && !matches!(e, Event::End(_)) {
                let debut = texte[..r.start].rfind('\n').map_or(0, |i| i + 1);
                let fin = debut + texte[debut..r.end.max(debut)].trim_end().len();
                let genre = match &e {
                    Event::Start(Tag::Heading { level, .. }) => Genre::Titre(*level as u8),
                    Event::Start(Tag::CodeBlock(_)) => Genre::Code,
                    _ => Genre::Autre,
                };
                doc.blocs.push(Bloc {
                    octets: debut..fin,
                    ligne: lignes.de(debut),
                    genre,
                    code: (genre == Genre::Code).then(String::new),
                });
            }
            match e {
                Event::Start(tag) => {
                    profondeur += 1;
                    if let Tag::Heading { level, .. } = tag {
                        titre = Some(Titre {
                            niveau: level as u8,
                            texte: String::new(),
                            ligne: lignes.de(r.start),
                            bloc: doc.blocs.len() - 1,
                        });
                    }
                }
                Event::End(tag) => {
                    profondeur -= 1;
                    if let TagEnd::Heading(_) = tag
                        && let Some(mut t) = titre.take()
                    {
                        t.texte = t.texte.trim().to_owned();
                        doc.titres.push(t);
                    }
                }
                Event::Text(s) | Event::Code(s) => {
                    if let Some(t) = &mut titre {
                        t.texte.push_str(&s);
                    } else if profondeur == 1
                        && let Some(c) = doc.blocs.last_mut().and_then(|b| b.code.as_mut())
                    {
                        c.push_str(&s);
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    if let Some(t) = &mut titre {
                        t.texte.push(' ');
                    }
                }
                _ => {}
            }
        }
        doc
    }

    /// Ce que copier le bloc `i` donne.
    pub fn copie<'a>(&'a self, texte: &'a str, i: usize) -> Option<&'a str> {
        let b = self.blocs.get(i)?;
        Some(match &b.code {
            Some(c) => c.strip_suffix('\n').unwrap_or(c),
            None => &texte[b.octets.clone()],
        })
    }

    /// Le bloc à la ligne donnée ; entre deux blocs, celui d'avant.
    pub fn a_la_ligne(&self, ligne: usize) -> Option<usize> {
        let n = self.blocs.partition_point(|b| b.ligne <= ligne);
        (!self.blocs.is_empty()).then(|| n.saturating_sub(1))
    }

    /// La section du bloc `i` : son titre et tout ce qui suit, jusqu'au
    /// prochain titre de même niveau ou plus haut. Avant le premier titre :
    /// ce qui le précède.
    pub fn section(&self, i: usize) -> Option<Range<usize>> {
        self.blocs.get(i)?;
        let niveau = |b: &Bloc| match b.genre {
            Genre::Titre(n) => Some(n),
            _ => None,
        };
        let (debut, n) = (0..=i)
            .rev()
            .find_map(|k| Some((k, niveau(&self.blocs[k])?)))
            .unwrap_or((0, 6));
        let fin = (debut + 1..self.blocs.len())
            .find(|&k| niveau(&self.blocs[k]).is_some_and(|m| m <= n))
            .unwrap_or(self.blocs.len());
        Some(self.blocs[debut].octets.start..self.blocs[fin - 1].octets.end)
    }

    /// Le dernier titre commencé à cette ligne.
    pub fn titre_a_la_ligne(&self, ligne: usize) -> Option<usize> {
        self.titres
            .partition_point(|t| t.ligne <= ligne)
            .checked_sub(1)
    }

    /// Le dernier titre commencé à ce bloc.
    pub fn titre_au_bloc(&self, bloc: usize) -> Option<usize> {
        self.titres
            .partition_point(|t| t.bloc <= bloc)
            .checked_sub(1)
    }
}

/// Le paragraphe d'un texte brut autour de `ligne` : les lignes pleines qui
/// se suivent. `None` sur une ligne vide.
pub fn paragraphe(texte: &str, ligne: usize) -> Option<&str> {
    let mut debut = 0;
    let (mut n, mut o) = (0, 0);
    let mut dedans = false;
    for l in texte.split_inclusive('\n') {
        if l.trim().is_empty() {
            if dedans {
                return Some(texte[debut..o].trim_end());
            }
            if n >= ligne {
                return None;
            }
            debut = o + l.len();
        } else if n == ligne {
            dedans = true;
        }
        o += l.len();
        n += 1;
    }
    dedans.then(|| texte[debut..].trim_end())
}

/// Numéros de ligne d'octets demandés dans l'ordre, en une seule lecture.
struct Lignes<'a> {
    texte: &'a str,
    octet: usize,
    ligne: usize,
}

impl<'a> Lignes<'a> {
    fn new(texte: &'a str) -> Self {
        Self {
            texte,
            octet: 0,
            ligne: 0,
        }
    }

    fn de(&mut self, o: usize) -> usize {
        if o < self.octet {
            (self.octet, self.ligne) = (0, 0);
        }
        let vus = &self.texte.as_bytes()[self.octet..o];
        self.ligne += memchr::memchr_iter(b'\n', vus).count();
        self.octet = o;
        self.ligne
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\
intro [lien][a]

# Un `code`
texte
sur deux lignes

```rust
fn a() {}

fn b() {}
```

## Deux
- x
  - y

- z

| a | b |
|---|---|
| 1 |   |

    retrait
      plus

# Trois
fin

[a]: https://exemple.org
";

    fn copie(doc: &Document, i: usize) -> &str {
        doc.copie(DOC, i).unwrap()
    }

    #[test]
    fn blocs_copies() {
        let d = Document::lire(DOC);
        assert_eq!(d.blocs.len(), 10);
        assert_eq!(copie(&d, 0), "intro [lien][a]");
        assert_eq!(copie(&d, 1), "# Un `code`");
        assert_eq!(copie(&d, 2), "texte\nsur deux lignes");
        assert_eq!(copie(&d, 3), "fn a() {}\n\nfn b() {}");
        assert_eq!(copie(&d, 5), "- x\n  - y\n\n- z");
        assert_eq!(copie(&d, 6), "| a | b |\n|---|---|\n| 1 |   |");
        // Le retrait fait partie de l'étendue (le bloc se relit seul), pas
        // du code copié.
        assert_eq!(copie(&d, 7), "retrait\n  plus");
        assert!(DOC[d.blocs[7].octets.clone()].starts_with("    retrait"));
        assert_eq!(d.definitions, "[a]: https://exemple.org");
    }

    #[test]
    fn lignes_et_sections() {
        let d = Document::lire(DOC);
        let ligne = |s: &str| DOC.lines().position(|l| l == s).unwrap();
        assert_eq!(d.a_la_ligne(ligne("sur deux lignes")), Some(2));
        assert_eq!(d.a_la_ligne(ligne("fn b() {}")), Some(3));
        // Entre deux blocs, celui d'avant.
        assert_eq!(d.a_la_ligne(ligne("## Deux") - 1), Some(3));
        assert_eq!(d.a_la_ligne(9999), Some(9));
        let s = |i| &DOC[d.section(i).unwrap()];
        assert_eq!(s(0), "intro [lien][a]");
        assert!(s(2).starts_with("# Un") && s(2).ends_with("      plus"));
        assert!(s(6).starts_with("## Deux") && s(6).ends_with("      plus"));
        assert_eq!(s(9), "# Trois\nfin");
        assert_eq!(d.section(10), None);
    }

    #[test]
    fn plan() {
        let d = Document::lire(DOC);
        let v: Vec<_> = d
            .titres
            .iter()
            .map(|t| (t.niveau, t.texte.as_str(), t.ligne))
            .collect();
        assert_eq!(v, [(1, "Un code", 2), (2, "Deux", 12), (1, "Trois", 25)]);
        assert_eq!(d.titre_a_la_ligne(0), None);
        assert_eq!(d.titre_a_la_ligne(13), Some(1));
        assert_eq!(d.titre_au_bloc(0), None);
        assert_eq!(d.titre_au_bloc(8), Some(2));
        // Un dièse dans du code n'est pas un titre ; un titre souligné ou
        // dans une citation, si.
        let d = Document::lire("```\n# non\n```\nOui\n===\n\n> ## cité\n");
        let v: Vec<_> = d.titres.iter().map(|t| (&*t.texte, t.ligne)).collect();
        assert_eq!(v, [("Oui", 3), ("cité", 6)]);
    }

    #[test]
    fn textes_limites() {
        for s in [
            "",
            "\n\n",
            "[a]: b",
            "---",
            "```\nouvert",
            "a\r\n\r\n# b\r\n",
        ] {
            let d = Document::lire(s);
            for i in 0..d.blocs.len() {
                assert!(d.copie(s, i).is_some(), "{s:?}");
                assert!(d.section(i).is_some(), "{s:?}");
            }
        }
        assert_eq!(Document::lire("").a_la_ligne(0), None);
        assert_eq!(Document::lire("a\r\n\r\n# b\r\n").titres[0].ligne, 2);
    }

    #[test]
    fn paragraphes_de_texte_brut() {
        let t = "a\nb\n\n \nc\nd";
        assert_eq!(paragraphe(t, 0), Some("a\nb"));
        assert_eq!(paragraphe(t, 1), Some("a\nb"));
        assert_eq!(paragraphe(t, 2), None);
        assert_eq!(paragraphe(t, 3), None);
        assert_eq!(paragraphe(t, 4), Some("c\nd"));
        assert_eq!(paragraphe(t, 9), None);
        assert_eq!(paragraphe("", 0), None);
    }
}
