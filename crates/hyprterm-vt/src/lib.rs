//! Moteur de terminal de HyprTerm.
//!
//! Portage en Rust du cœur de [kitty](https://sw.kovidgoyal.net/kitty/)
//! (Copyright (C) Kovid Goyal <kovid at kovidgoyal.net>, GPLv3) : rien
//! d'entrée-sortie, rien d'interface. Le PTY, le rendu et l'application
//! vivent dans d'autres crates (`hyprterm-pty`, `hyprterm-view`,
//! `hyprdesk-term`) ; d'autres applications iced peuvent embarquer celle-ci.
//!
//! - [`parser`] : analyseur des séquences d'échappement (`vt-parser.c`). Il
//!   appelle un [`parser::Handler`], que l'écran implémente.
//! - [`charsets`] : jeux de caractères ESC ( et ESC ) (`charsets.c`).
//! - [`utf8`] : décodeur UTF-8 incrémental (`charsets.c`, `simd-string.c`).
//! - [`keys`] : encodage des touches pour le programme du terminal, protocole
//!   clavier de kitty compris (`key_encoding.c`).

pub mod charsets;
pub mod keys;
pub mod parser;
pub mod utf8;

mod charset_tables;

pub use parser::{Handler, Parser, Region, VteState};
