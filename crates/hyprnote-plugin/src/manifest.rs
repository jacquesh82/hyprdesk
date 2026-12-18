//! Ce qu'un plugin déclare : nom, permissions, actions, panneau.

use mlua::{Table, Value};
use serde::{Deserialize, Serialize};

/// Version de l'API `hn.*`.
pub const API: i64 = 1;

/// Ce qu'un plugin demande, accordé à son activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Texte du document ouvert et sa sélection.
    ReadDocument,
    /// Proposer des modifications (la personne les applique).
    EditDocument,
    /// Poser des questions à LYRA (ou au fournisseur choisi dans hyprdesk) :
    /// ce que le plugin envoie quitte HyprNote.
    Ai,
}

impl Permission {
    pub const ALL: [Permission; 3] = [
        Permission::ReadDocument,
        Permission::EditDocument,
        Permission::Ai,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Permission::ReadDocument => "read_document",
            Permission::EditDocument => "edit_document",
            Permission::Ai => "ai",
        }
    }

    pub fn parse(s: &str) -> Option<Permission> {
        Self::ALL.into_iter().find(|p| p.name() == s)
    }

    /// Ce que la permission donne, en clair.
    pub fn label(self, fr: bool) -> &'static str {
        match (self, fr) {
            (Permission::ReadDocument, true) => "Lire le document ouvert",
            (Permission::ReadDocument, false) => "Read the open document",
            (Permission::EditDocument, true) => "Proposer des modifications, que vous appliquez",
            (Permission::EditDocument, false) => "Suggest changes, which you apply",
            (Permission::Ai, true) => "Envoyer du texte à LYRA (ou au service IA choisi)",
            (Permission::Ai, false) => "Send text to LYRA (or the chosen AI service)",
        }
    }
}

/// Une commande du plugin : bouton de la barre, raccourci.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub id: String,
    pub label: String,
    /// Raccourci proposé (`ctrl+shift+l`).
    pub key: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub description: String,
    pub permissions: Vec<Permission>,
    pub actions: Vec<Action>,
    /// Titre de l'onglet du panneau, si le plugin en a un.
    pub panel: Option<String>,
}

const MAX_ITEMS: usize = 50;

pub(crate) fn text(t: &Table, key: &str) -> Option<String> {
    t.get::<Option<String>>(key)
        .ok()
        .flatten()
        .map(|s| s.chars().filter(|c| !c.is_control()).take(300).collect())
}

impl Manifest {
    /// La table rendue par le fichier du plugin.
    pub fn read(id: &str, t: &Table, fr: bool) -> Result<Manifest, String> {
        let api = t.get::<Option<i64>>("api").ok().flatten().unwrap_or(API);
        if api > API {
            return Err(if fr {
                format!("demande l'API {api}, ce HyprNote a la {API}")
            } else {
                format!("needs API {api}, this HyprNote has {API}")
            });
        }
        let mut permissions = Vec::new();
        if let Ok(Some(l)) = t.get::<Option<Table>>("permissions") {
            for p in l.sequence_values::<String>().filter_map(Result::ok) {
                let p = Permission::parse(&p).ok_or_else(|| {
                    if fr {
                        format!("permission inconnue : {p}")
                    } else {
                        format!("unknown permission: {p}")
                    }
                })?;
                if !permissions.contains(&p) {
                    permissions.push(p);
                }
            }
        }
        let actions = t
            .get::<Option<Table>>("actions")
            .ok()
            .flatten()
            .map(|l| {
                l.sequence_values::<Table>()
                    .take(MAX_ITEMS)
                    .filter_map(Result::ok)
                    .filter_map(|a| {
                        Some(Action {
                            id: text(&a, "id")?,
                            label: text(&a, "label")?,
                            key: text(&a, "key"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let panel = match t.get::<Value>("panel") {
            Ok(Value::Table(p)) => Some(text(&p, "title").unwrap_or_else(|| id.to_owned())),
            _ => None,
        };
        Ok(Manifest {
            name: text(t, "name").unwrap_or_else(|| id.to_owned()),
            description: text(t, "description").unwrap_or_default(),
            permissions,
            actions,
            panel,
        })
    }
}
