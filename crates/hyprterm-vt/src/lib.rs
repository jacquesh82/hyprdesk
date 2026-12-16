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
//! - [`cell`], [`store`], [`line`], [`linebuf`], [`history`] : cellules,
//!   styles, lignes, grille et historique (`line.c`, `line-buf.c`,
//!   `history.c`, `cursor.c`).
//! - [`graphics`] : images du protocole graphique (`graphics.c`). Les
//!   fichiers passent par un [`graphics::io::GraphicsIo`] de l'appelant.
//! - [`multicell`] : caractères agrandis du protocole de taille de texte
//!   (OSC 66, `parse-multicell-command.h`, `screen.c`).
//! - [`screen`] : l'écran, qui reçoit les commandes de l'analyseur
//!   (`screen.c`).

mod ansi;
pub mod cell;
pub mod charsets;
pub mod colors;
pub mod graphics;
pub mod history;
pub mod keys;
pub mod line;
pub mod linebuf;
pub mod links;
pub mod mouse;
pub mod multicell;
pub mod parser;
pub mod paths;
mod resize;
pub mod screen;
pub mod selection;
pub mod store;
pub mod utf8;
pub mod words;

mod charset_tables;

pub use parser::{Handler, Parser, Region, VteState};
pub use screen::Screen;
