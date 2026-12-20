//! Ce qu'un plugin déclare : nom, permissions, options, actions, motifs.

use mlua::{Lua, Table, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version de l'API `ht.*`.
pub const API: i64 = 1;

/// Ce qu'un plugin demande, accordé à son activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Texte visible, historique, dossier, titre, ligne de commande.
    ReadScreen,
    /// Écrire dans un terminal.
    SendText,
    /// Lancer des programmes.
    Exec,
    /// Écrire un secret du trousseau dans un terminal, sans le lire.
    Secrets,
}

impl Permission {
    pub const ALL: [Permission; 4] = [
        Permission::ReadScreen,
        Permission::SendText,
        Permission::Exec,
        Permission::Secrets,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Permission::ReadScreen => "read_screen",
            Permission::SendText => "send_text",
            Permission::Exec => "exec",
            Permission::Secrets => "secrets",
        }
    }

    pub fn parse(s: &str) -> Option<Permission> {
        Self::ALL.into_iter().find(|p| p.name() == s)
    }

    /// Ce que la permission donne, en clair.
    pub fn label(self) -> &'static str {
        use hyprdesk_i18n::tr;
        match self {
            Permission::ReadScreen => tr("Lire le texte affiché dans vos terminaux"),
            Permission::SendText => tr("Écrire dans vos terminaux à votre place"),
            Permission::Exec => tr("Lancer des programmes sur votre machine"),
            Permission::Secrets => tr("Remplir un mot de passe du trousseau, sans pouvoir le lire"),
        }
    }
}

/// Une commande du plugin : palette, raccourci.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub id: String,
    pub label: String,
    /// Raccourci proposé (`ctrl+shift+f`).
    pub key: Option<String>,
}

/// Texte reconnu à l'écran (Ctrl + clic, menu contextuel).
#[derive(Debug, Clone, PartialEq)]
pub struct Hint {
    /// Expression régulière.
    pub pattern: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub description: String,
    pub permissions: Vec<Permission>,
    /// Options et leur valeur de départ (booléen, nombre, texte).
    pub options: BTreeMap<String, serde_json::Value>,
    /// Nom affiché de chaque option.
    pub labels: BTreeMap<String, String>,
    pub actions: Vec<Action>,
    pub hints: Vec<Hint>,
    pub menu: bool,
    pub status: bool,
    pub profiles: bool,
}

const MAX_ITEMS: usize = 100;

fn text(t: &Table, key: &str) -> Option<String> {
    t.get::<Option<String>>(key)
        .ok()
        .flatten()
        .map(|s| s.chars().filter(|c| !c.is_control()).take(300).collect())
}

fn list(t: &Table, key: &str) -> Vec<Table> {
    t.get::<Option<Table>>(key)
        .ok()
        .flatten()
        .map(|l| {
            l.sequence_values::<Table>()
                .take(MAX_ITEMS)
                .filter_map(Result::ok)
                .collect()
        })
        .unwrap_or_default()
}

impl Manifest {
    /// La table rendue par le fichier du plugin.
    pub fn read(lua: &Lua, id: &str, t: &Table) -> Result<Manifest, String> {
        let api = t.get::<Option<i64>>("api").ok().flatten().unwrap_or(API);
        if api > API {
            return Err(hyprdesk_i18n::tr!(
                "demande l'API {a}, ce HyprTerm a la {b}",
                a = api,
                b = API
            ));
        }
        let mut permissions = Vec::new();
        if let Ok(Some(l)) = t.get::<Option<Table>>("permissions") {
            for p in l.sequence_values::<String>().filter_map(Result::ok) {
                let p = Permission::parse(&p)
                    .ok_or_else(|| hyprdesk_i18n::tr!("permission inconnue : {p}", p = p))?;
                if !permissions.contains(&p) {
                    permissions.push(p);
                }
            }
        }
        let options = match t.get::<Value>("options") {
            Ok(v @ Value::Table(_)) => crate::sandbox::to_json(lua, v)?
                .as_object()
                .map(|o| {
                    o.iter()
                        .filter(|(_, v)| v.is_boolean() || v.is_number() || v.is_string())
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect()
                })
                .unwrap_or_default(),
            _ => BTreeMap::new(),
        };
        let labels = t
            .get::<Option<Table>>("labels")
            .ok()
            .flatten()
            .map(|l| l.pairs::<String, String>().filter_map(Result::ok).collect())
            .unwrap_or_default();
        let function = |k: &str| matches!(t.get::<Value>(k), Ok(Value::Function(_)));
        Ok(Manifest {
            name: text(t, "name").unwrap_or_else(|| id.to_owned()),
            description: text(t, "description").unwrap_or_default(),
            permissions,
            options,
            labels,
            actions: list(t, "actions")
                .iter()
                .filter_map(|a| {
                    Some(Action {
                        id: text(a, "id")?,
                        label: text(a, "label")?,
                        key: text(a, "key"),
                    })
                })
                .collect(),
            hints: list(t, "hints")
                .iter()
                .filter_map(|h| {
                    Some(Hint {
                        pattern: text(h, "pattern")?,
                        label: text(h, "label")?,
                    })
                })
                .collect(),
            menu: function("menu"),
            status: function("status"),
            profiles: function("profiles"),
        })
    }
}
