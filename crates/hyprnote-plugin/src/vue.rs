//! Le panneau qu'un plugin décrit (`hn.panel{…}`) : une liste de blocs,
//! que l'application dessine. Le plugin ne dessine rien lui-même ; il reçoit
//! les gestes (bouton, champ validé) par `panel.event`.
//!
//! ```lua
//! hn.panel{
//!     { type = "title", text = "LYRA" },
//!     { type = "text", text = "…", tone = "muted" },     -- muted, error
//!     { type = "markdown", text = "**Réponse** …" },
//!     { type = "buttons", { id = "resume", label = "Résumer", primary = true } },
//!     { type = "input", id = "question", placeholder = "…", submit = "Envoyer" },
//!     { type = "busy", text = "LYRA réfléchit…" },
//!     { type = "separator" },
//! }
//! ```

use mlua::{Table, Value};

use crate::manifest::text;

/// Blocs d'un panneau au plus.
const MAX_BLOCS: usize = 200;
/// Boutons d'une rangée au plus.
const MAX_BOUTONS: usize = 24;
/// Texte d'un bloc au plus (caractères).
const MAX_TEXTE: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ton {
    #[default]
    Normal,
    Discret,
    Erreur,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bouton {
    pub id: String,
    pub label: String,
    pub principal: bool,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Bloc {
    Titre(String),
    Texte(String, Ton),
    Markdown(String),
    Boutons(Vec<Bouton>),
    Champ {
        id: String,
        indication: String,
        /// Libellé du bouton d'envoi ; l'Entrée envoie aussi.
        envoyer: Option<String>,
    },
    Attente(String),
    Separateur,
}

fn long(t: &Table, key: &str) -> String {
    t.get::<Option<String>>(key)
        .ok()
        .flatten()
        .map(|s| {
            s.chars()
                .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
                .take(MAX_TEXTE)
                .collect()
        })
        .unwrap_or_default()
}

fn bouton(t: &Table) -> Option<Bouton> {
    Some(Bouton {
        id: text(t, "id")?,
        label: text(t, "label")?,
        principal: t
            .get::<Option<bool>>("primary")
            .ok()
            .flatten()
            .unwrap_or(false),
        actif: t
            .get::<Option<bool>>("enabled")
            .ok()
            .flatten()
            .unwrap_or(true),
    })
}

/// Les blocs décrits ; un bloc inconnu ou incomplet est sauté, pour qu'un
/// plugin plus récent reste lisible.
pub fn lire(t: &Table) -> Vec<Bloc> {
    let mut out = Vec::new();
    for b in t.sequence_values::<Value>().take(MAX_BLOCS) {
        let Ok(Value::Table(b)) = b else { continue };
        let genre = text(&b, "type").unwrap_or_default();
        let bloc = match genre.as_str() {
            "title" => Bloc::Titre(text(&b, "text").unwrap_or_default()),
            "text" => Bloc::Texte(
                long(&b, "text"),
                match text(&b, "tone").as_deref() {
                    Some("muted") => Ton::Discret,
                    Some("error") => Ton::Erreur,
                    _ => Ton::Normal,
                },
            ),
            "markdown" => Bloc::Markdown(long(&b, "text")),
            "buttons" => Bloc::Boutons(
                b.sequence_values::<Table>()
                    .take(MAX_BOUTONS)
                    .filter_map(Result::ok)
                    .filter_map(|t| bouton(&t))
                    .collect(),
            ),
            "input" => match text(&b, "id") {
                Some(id) => Bloc::Champ {
                    id,
                    indication: text(&b, "placeholder").unwrap_or_default(),
                    envoyer: text(&b, "submit"),
                },
                None => continue,
            },
            "busy" => Bloc::Attente(text(&b, "text").unwrap_or_default()),
            "separator" => Bloc::Separateur,
            _ => continue,
        };
        out.push(bloc);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocs_lus_et_inconnus_sautes() {
        let lua = mlua::Lua::new();
        let t: Table = lua
            .load(
                r#"return {
                    { type = "title", text = "LYRA" },
                    { type = "text", text = "a\nb", tone = "error" },
                    { type = "video", src = "x" },
                    { type = "buttons", { id = "r", label = "Résumer", primary = true }, { label = "sans id" } },
                    { type = "input", placeholder = "sans id" },
                    { type = "input", id = "q", submit = "Envoyer" },
                    "pas une table",
                    { type = "separator" },
                }"#,
            )
            .eval()
            .unwrap();
        let v = lire(&t);
        assert_eq!(
            v,
            vec![
                Bloc::Titre("LYRA".into()),
                Bloc::Texte("a\nb".into(), Ton::Erreur),
                Bloc::Boutons(vec![Bouton {
                    id: "r".into(),
                    label: "Résumer".into(),
                    principal: true,
                    actif: true
                }]),
                Bloc::Champ {
                    id: "q".into(),
                    indication: String::new(),
                    envoyer: Some("Envoyer".into())
                },
                Bloc::Separateur,
            ]
        );
    }
}
