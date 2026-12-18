//! Plugins de HyprNote (MLG-713).
//!
//! Sur le modèle de HyprTerm (`hyprterm-plugin`) : les fonctions ajoutées
//! sont des plugins Lua, ceux livrés avec HyprNote ([`BUILTIN`]) comme ceux
//! de la personne, sur la même API `hn.*`. Cette crate ne connaît ni iced
//! ni l'application : un plugin reçoit des [`Event`] et rend des [`Call`],
//! que l'application exécute.
//!
//! - [`registry`] trouve les plugins et garde ce que la personne a accordé ;
//! - [`host`] fait tourner chaque plugin dans son fil, avec son Lua, un temps
//!   borné par appel et un plafond de mémoire ;
//! - [`vue`] lit le panneau qu'un plugin décrit ;
//! - [`ia`] pose une question à LYRA (ou au fournisseur choisi dans
//!   hyprdesk), hors du fil du plugin.
//!
//! Un plugin ne modifie jamais le document lui-même : il propose
//! ([`Proposition`]), la personne applique.

pub mod host;
pub mod ia;
pub mod manifest;
pub mod registry;
pub mod sandbox;
pub mod vue;

pub use host::{Call, CallKind, Document, Event, Host, Portee, Proposition};
pub use manifest::{Action, Manifest, Permission};
pub use registry::{Found, Grants, Registry};
pub use vue::{Bloc, Bouton, Ton};

/// Plugins livrés dans le binaire : (nom, source).
pub const BUILTIN: &[(&str, &str)] = &[("lyra", include_str!("../plugins/lyra.lua"))];

/// Annotations LuaLS de l'API, posées à côté des plugins de la personne.
pub const META: &str = include_str!("../plugins/hyprnote.meta.lua");
