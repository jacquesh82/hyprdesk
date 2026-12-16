//! Plugins de HyprTerm (MLG-453).
//!
//! Le cœur reste petit ; les fonctions sont des plugins Lua, ceux livrés
//! avec HyprTerm ([`BUILTIN`]) comme ceux de l'utilisateur, sur la même API
//! `ht.*`. Cette crate ne connaît ni iced ni l'application : un plugin reçoit
//! des [`Event`] et rend des [`Call`], que l'application exécute.
//!
//! - [`registry`] trouve les plugins (dossiers de l'utilisateur, du système,
//!   puis ceux livrés) et garde ce que l'utilisateur a accordé ;
//! - [`host`] fait tourner chaque plugin dans son fil, avec son Lua, un temps
//!   borné par appel et un plafond de mémoire ;
//! - [`sandbox`] lit aussi la configuration `hyprterm.lua`, avec le même Lua
//!   sans entrées-sorties.

pub mod host;
pub mod manifest;
pub mod registry;
pub mod sandbox;

pub use host::{Call, CallKind, Event, Host, Reply};
pub use manifest::{Action, Manifest, Permission};
pub use registry::{Found, Grants, Registry};

/// Plugins livrés dans le binaire : (nom, source).
pub const BUILTIN: &[(&str, &str)] = &[
    ("search", include_str!("../plugins/search.lua")),
    ("notify-done", include_str!("../plugins/notify-done.lua")),
    ("links", include_str!("../plugins/links.lua")),
    ("keyring", include_str!("../plugins/keyring.lua")),
    ("ssh", include_str!("../plugins/ssh.lua")),
    ("screen", include_str!("../plugins/screen.lua")),
    ("containers", include_str!("../plugins/containers.lua")),
];

/// Annotations LuaLS de l'API, posées à côté des plugins de l'utilisateur.
pub const META: &str = include_str!("../plugins/hyprterm.meta.lua");
