// Portage de kitty/screen.c (cœur : dessin, curseur, défilement, modes,
// réponses) — Copyright (C) 2016-2026 Kovid Goyal <kovid at kovidgoyal.net>,
// GPLv3.

//! L'écran : grille principale et alternative, historique, curseur, modes.
//!
//! [`Screen`] implémente [`Handler`] : l'analyseur ([`crate::Parser`]) lui
//! passe les commandes du programme. Ce que l'écran doit dire au programme
//! (réponses DSR, DA, DECRQM…) s'accumule dans [`Screen::take_response`] ;
//! ce qu'il doit dire à l'application (titre, sonnerie…) dans
//! [`Screen::take_events`].
//!
//! Le défilement à l'écran, les sélections, le bidi et le rendu ne sont pas
//! ici : ce sont les autres étapes de MLG-449 et les crates de rendu.

use crate::cell::PromptKind;
use crate::cell::{Cell, CellStyle, LineAttrs};
use crate::charsets::translation_table;
use crate::colors::{ColorProfile, Dynamic, color_report, parse_color};
use crate::graphics::GraphicsManager;
use crate::graphics::io::{GraphicsIo, Unsupported};
use crate::graphics::placeholders::PLACEHOLDER;
use crate::history::HistoryBuf;
use crate::line;
use crate::linebuf::LineBuf;
use crate::parser::{Handler, Region};
use crate::resize::{Row, Tracked, rewrap};
use crate::store::{MAX_NUM_CODEPOINTS_PER_CELL, Store};
use std::collections::HashMap;
use unicode_segmentation::GraphemeCursor;
use unicode_width::UnicodeWidthChar;

mod graphics;

const BEL: u32 = 0x07;
const BS: u32 = 0x08;
const HT: u32 = 0x09;
const LF: u32 = 0x0a;
const VT: u32 = 0x0b;
const FF: u32 = 0x0c;
const CR: u32 = 0x0d;
const SO: u32 = 0x0e;
const SI: u32 = 0x0f;
const VS16: u32 = 0xfe0f;
const CSI_REP_MAX_REPETITIONS: u32 = 65535;

/// Version annoncée par XTVERSION et DA2.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Forme du curseur.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CursorShape {
    /// Celle des réglages.
    #[default]
    Default,
    Block,
    Beam,
    Underline,
    Hollow,
}

/// Curseur et style courant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cursor {
    /// Colonne ; vaut `columns` en attente de renvoi à la ligne.
    pub x: usize,
    pub y: usize,
    pub style: CellStyle,
    pub shape: CursorShape,
    pub non_blinking: bool,
}

/// Suivi de la souris demandé par le programme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MouseTracking {
    #[default]
    None,
    Button,
    Motion,
    Any,
}

/// Format des rapports de souris.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MouseProtocol {
    #[default]
    Normal,
    Utf8,
    Sgr,
    Urxvt,
    SgrPixel,
}

/// Modes de l'écran (`ScreenModes` de kitty).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modes {
    pub lnm: bool,
    pub irm: bool,
    pub bdsm: bool,
    pub decckm: bool,
    pub deccolm: bool,
    pub decscnm: bool,
    pub decom: bool,
    pub decawm: bool,
    pub decarm: bool,
    pub dectcem: bool,
    pub decsace: bool,
    pub bracketed_paste: bool,
    pub focus_tracking: bool,
    pub color_preference_notification: bool,
    pub visibility_reports: bool,
    pub inband_resize_notification: bool,
    pub paste_events: bool,
    pub detailed_mouse_events: bool,
    pub handle_termios_signals: bool,
    pub bidi_autodetect: bool,
    pub mouse_tracking: MouseTracking,
    pub mouse_protocol: MouseProtocol,
}

impl Default for Modes {
    fn default() -> Self {
        Modes {
            lnm: false,
            irm: false,
            bdsm: false,
            decckm: false,
            deccolm: false,
            decscnm: false,
            decom: false,
            decawm: true,
            decarm: true,
            dectcem: true,
            decsace: false,
            bracketed_paste: false,
            focus_tracking: false,
            color_preference_notification: false,
            visibility_reports: false,
            inband_resize_notification: false,
            paste_events: false,
            detailed_mouse_events: false,
            handle_termios_signals: false,
            bidi_autodetect: false,
            mouse_tracking: MouseTracking::None,
            mouse_protocol: MouseProtocol::Normal,
        }
    }
}

/// Numéros des modes, privés décalés de 5 bits comme chez kitty.
pub mod mode {
    pub const LNM: u32 = 20;
    pub const IRM: u32 = 4;
    pub const BDSM: u32 = 8;
    pub const DECCKM: u32 = 1 << 5;
    pub const DECCOLM: u32 = 3 << 5;
    pub const DECSCLM: u32 = 4 << 5;
    pub const DECSCNM: u32 = 5 << 5;
    pub const DECOM: u32 = 6 << 5;
    pub const DECAWM: u32 = 7 << 5;
    pub const DECARM: u32 = 8 << 5;
    pub const CONTROL_CURSOR_BLINK: u32 = 12 << 5;
    pub const DECTCEM: u32 = 25 << 5;
    pub const DECNRCM: u32 = 42 << 5;
    pub const TOGGLE_ALT_SCREEN_1: u32 = 47 << 5;
    pub const MOUSE_BUTTON_TRACKING: u32 = 1000 << 5;
    pub const MOUSE_MOTION_TRACKING: u32 = 1002 << 5;
    pub const MOUSE_MOVE_TRACKING: u32 = 1003 << 5;
    pub const FOCUS_TRACKING: u32 = 1004 << 5;
    pub const MOUSE_UTF8_MODE: u32 = 1005 << 5;
    pub const MOUSE_SGR_MODE: u32 = 1006 << 5;
    pub const MOUSE_URXVT_MODE: u32 = 1015 << 5;
    pub const MOUSE_SGR_PIXEL_MODE: u32 = 1016 << 5;
    pub const TOGGLE_ALT_SCREEN_2: u32 = 1047 << 5;
    pub const SAVE_CURSOR: u32 = 1048 << 5;
    pub const ALTERNATE_SCREEN: u32 = 1049 << 5;
    pub const BRACKETED_PASTE: u32 = 2004 << 5;
    pub const PENDING_UPDATE: u32 = 2026 << 5;
    pub const COLOR_PREFERENCE_NOTIFICATION: u32 = 2031 << 5;
    pub const VISIBILITY_REPORTS: u32 = 2033 << 5;
    pub const INBAND_RESIZE_NOTIFICATION: u32 = 2048 << 5;
    pub const BIDI_AUTODETECT: u32 = 2501 << 5;
    pub const PASTE_EVENTS: u32 = 5522 << 5;
    pub const DETAILED_MOUSE_EVENTS: u32 = 5523 << 5;
    pub const HANDLE_TERMIOS_SIGNALS: u32 = 19997 << 5;
}

/// Ce que l'écran signale à l'application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenEvent {
    Bell,
    Title(String),
    Icon(String),
    /// CSI 22/23 t : `push` (sinon pop), pour le titre et/ou l'icône.
    TitleStack {
        push: bool,
        title: bool,
        icon: bool,
    },
    /// Le programme veut être prévenu d'un redimensionnement (mode 2048).
    ResizeNotificationRequested,
    /// CSI ? 996 n.
    ColorSchemePreferenceRequested,
    /// Remise à zéro (dure, ou douce avec DECSTR).
    Reset {
        hard: bool,
    },
    /// Message d'erreur de l'analyseur.
    ParseError(String),
    /// OSC 7 (ou 9;9) : dossier courant, tel que reçu (`file://hôte/chemin`).
    Cwd(String),
    /// OSC 9, 99, 777, 1337 : notification.
    Notification {
        code: i32,
        payload: Vec<u8>,
    },
    /// OSC 52 et 5522 : presse-papiers (`code` -52 : morceau d'un long OSC 52).
    Clipboard {
        code: i32,
        payload: Vec<u8>,
    },
    /// OSC 133 ; A : début d'invite.
    PromptStart {
        secondary: bool,
    },
    /// OSC 133 ; C : la commande démarre.
    CommandStart {
        cmdline: String,
    },
    /// OSC 133 ; D : la commande est finie (code de sortie tel que reçu).
    CommandFinished {
        status: String,
    },
    /// Les couleurs ont changé (OSC 4, 10–19, 104–119, piles).
    ColorsChanged,
    /// OSC 7501 : état d'avancement du programme.
    ProgramStatus(String),
    /// OSC 5524 : demande de jeton d'activation.
    ActivationToken(String),
    /// OSC 21 : protocole des couleurs de kitty.
    ColorControl(Vec<u8>),
    /// OSC 5113 : transfert de fichiers.
    FileTransmission(Vec<u8>),
    /// DCS @ kitty-… (contrôle à distance, kittens).
    KittyDcs {
        name: &'static str,
        payload: Vec<u8>,
    },
}

/// Liens (OSC 8) d'un écran : chaque couple identifiant + adresse reçoit un
/// numéro, rangé dans les cellules.
#[derive(Debug, Default)]
pub struct HyperlinkPool {
    index: HashMap<String, u16>,
    urls: Vec<String>,
}

impl HyperlinkPool {
    /// Numéro du lien (1 et plus ; 0 si la table est pleine).
    pub fn get_or_insert(&mut self, id: Option<&str>, url: &str) -> u16 {
        let key = format!("{}:{url}", id.unwrap_or(""));
        if let Some(&n) = self.index.get(&key) {
            return n;
        }
        if self.urls.len() >= u16::MAX as usize {
            return 0;
        }
        self.urls.push(url.to_owned());
        let n = self.urls.len() as u16;
        self.index.insert(key, n);
        n
    }

    /// Adresse d'un numéro de lien.
    pub fn url(&self, link: u16) -> Option<&str> {
        (link > 0)
            .then(|| self.urls.get(link as usize - 1).map(String::as_str))
            .flatten()
    }

    pub fn clear(&mut self) {
        self.index.clear();
        self.urls.clear();
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Charsets {
    g: [Option<&'static [u32; 256]>; 2],
    current: usize,
}

impl Charsets {
    fn map(&self, ch: u32) -> u32 {
        match self.g[self.current] {
            Some(t) if ch < 256 => t[ch as usize],
            _ => ch,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Savepoint {
    cursor: Cursor,
    decom: bool,
    decawm: bool,
    decscnm: bool,
    charsets: Charsets,
    valid: bool,
}

/// Largeur d'un caractère à l'écran : 2 (large), 1, 0 (combinant) ; `None`
/// pour un caractère de contrôle.
pub fn char_width(ch: u32) -> Option<usize> {
    let c = char::from_u32(ch)?;
    if c.is_control() {
        return None;
    }
    // Les indicateurs régionaux sont larges chez kitty (drapeaux).
    if (0x1f1e6..=0x1f1ff).contains(&ch) {
        return Some(2);
    }
    Some(c.width().unwrap_or(1))
}

/// Efface les morceaux de caractères multicell incomplets d'une ligne
/// (après un décalage ou une troncature).
fn fix_incomplete_multicell_chars(cells: &mut [Cell], replace_with_spaces: bool) {
    let columns = cells.len();
    let mut x = 0;
    while x < columns {
        let c = cells[x];
        if !c.is_multicell() {
            x += 1;
            continue;
        }
        let span = (c.width as usize * c.scale.max(1) as usize).max(1);
        let complete = c.x == 0
            && x + span <= columns
            && (1..span).all(|i| {
                let n = &cells[x + i];
                n.is_multicell() && n.x as usize == i && n.raw_text() == c.raw_text()
            });
        if complete {
            x += span;
            continue;
        }
        // Orphelin : jusqu'au prochain début de caractère.
        let mut e = x + 1;
        while e < columns && cells[e].is_multicell() && cells[e].x != 0 {
            e += 1;
        }
        for cell in &mut cells[x..e] {
            let style = cell.style;
            *cell = Cell::blank(style);
            if replace_with_spaces {
                cell.set_char(' ' as u32);
            }
        }
        x = e;
    }
}

fn init_tabstops(columns: usize) -> Vec<bool> {
    (0..columns).map(|i| i % 8 == 0).collect()
}

/// L'écran d'un terminal.
pub struct Screen {
    columns: usize,
    lines: usize,
    main: LineBuf,
    alt: LineBuf,
    on_alt: bool,
    pub history: HistoryBuf,
    pub store: Store,
    pub colors: ColorProfile,
    pub hyperlinks: HyperlinkPool,
    command_running: bool,
    /// OSC 133 ; B : où commence la saisie de la commande (ligne absolue,
    /// colonne), tant que l'invite est là.
    input_start: Option<(i64, usize)>,
    /// Lignes de l'écran principal parties vers le haut (numérotation
    /// absolue des lignes, pour la sélection).
    scrolled_total: i64,
    /// Change quand le contenu est remplacé (effacement, écran alternatif,
    /// remise à zéro, taille) : les sélections tombent.
    generation: u64,
    pub cursor: Cursor,
    pub modes: Modes,
    saved_modes: Modes,
    margin_top: usize,
    margin_bottom: usize,
    main_tabstops: Vec<bool>,
    alt_tabstops: Vec<bool>,
    main_savepoint: Savepoint,
    alt_savepoint: Savepoint,
    charsets: Charsets,
    main_key_flags: [u8; 8],
    alt_key_flags: [u8; 8],
    last_graphic_char: u32,
    active_hyperlink: u16,
    pending_update: bool,
    /// Lignes de l'historique au-dessus de la vue (0 : en bas).
    pub scrolled_by: usize,
    /// Au redimensionnement, des lignes de l'historique redescendent dans
    /// la place gagnée (`scrollback_fill_enlarged_window` de kitty).
    pub fill_enlarged_window: bool,
    /// Taille d'une cellule en pixels (rapports CSI 14/16 t).
    pub cell_width: usize,
    pub cell_height: usize,
    main_graphics: GraphicsManager,
    alt_graphics: GraphicsManager,
    graphics_io: Box<dyn GraphicsIo>,
    response: Vec<u8>,
    events: Vec<ScreenEvent>,
    chars_scratch: Vec<u32>,
}

impl Screen {
    pub fn new(lines: usize, columns: usize, scrollback: usize) -> Self {
        let lines = lines.max(1);
        let columns = columns.max(1);
        Screen {
            columns,
            lines,
            main: LineBuf::new(lines, columns),
            alt: LineBuf::new(lines, columns),
            on_alt: false,
            history: HistoryBuf::new(scrollback, columns),
            store: Store::default(),
            colors: ColorProfile::default(),
            hyperlinks: HyperlinkPool::default(),
            command_running: false,
            input_start: None,
            scrolled_total: 0,
            generation: 0,
            cursor: Cursor::default(),
            modes: Modes::default(),
            saved_modes: Modes::default(),
            margin_top: 0,
            margin_bottom: lines - 1,
            main_tabstops: init_tabstops(columns),
            alt_tabstops: init_tabstops(columns),
            main_savepoint: Savepoint::default(),
            alt_savepoint: Savepoint::default(),
            charsets: Charsets::default(),
            main_key_flags: [0; 8],
            alt_key_flags: [0; 8],
            last_graphic_char: 0,
            active_hyperlink: 0,
            pending_update: false,
            scrolled_by: 0,
            fill_enlarged_window: false,
            cell_width: 10,
            cell_height: 20,
            main_graphics: GraphicsManager::new(0),
            alt_graphics: GraphicsManager::new(1 << 48),
            graphics_io: Box::new(Unsupported),
            response: Vec::new(),
            events: Vec::new(),
            chars_scratch: Vec::new(),
        }
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn lines(&self) -> usize {
        self.lines
    }

    pub fn margins(&self) -> (usize, usize) {
        (self.margin_top, self.margin_bottom)
    }

    /// Grille affichée (principale ou alternative).
    pub fn linebuf(&self) -> &LineBuf {
        if self.on_alt { &self.alt } else { &self.main }
    }

    fn lb(&mut self) -> &mut LineBuf {
        if self.on_alt {
            &mut self.alt
        } else {
            &mut self.main
        }
    }

    pub fn is_main_screen(&self) -> bool {
        !self.on_alt
    }

    /// Mise à jour synchronisée en cours (mode 2026).
    pub fn pending_update(&self) -> bool {
        self.pending_update
    }

    /// Lien actif (OSC 8).
    pub fn active_hyperlink(&self) -> u16 {
        self.active_hyperlink
    }

    /// Ce qu'il faut écrire au programme.
    pub fn take_response(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.response)
    }

    /// Ce qu'il faut signaler à l'application.
    pub fn take_events(&mut self) -> Vec<ScreenEvent> {
        std::mem::take(&mut self.events)
    }

    /// Génération du contenu (voir [`crate::selection::Selection`]).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn bump_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// Numéro absolu de la ligne visible `y` (vue éventuellement remontée
    /// dans l'historique).
    pub fn absolute_line_of_visible(&self, y: usize) -> i64 {
        self.scrolled_total + y as i64 - self.scrolled_by.min(self.history.count()) as i64
    }

    /// Cellules d'une ligne absolue (historique ou écran), si elle existe
    /// encore.
    pub fn absolute_line(&self, abs: i64) -> Option<&[Cell]> {
        let total = self.scrolled_total;
        if abs >= total {
            let y = (abs - total) as usize;
            (y < self.lines).then(|| self.linebuf().line(y))
        } else {
            let lnum = (total - 1 - abs) as usize;
            (lnum < self.history.count()).then(|| self.history.line(lnum))
        }
    }

    /// La ligne absolue se poursuit sur la suivante.
    pub fn absolute_line_wraps(&self, abs: i64) -> bool {
        self.absolute_line(abs).is_some_and(|c| {
            c.len() == self.columns && c.last().is_some_and(Cell::next_char_was_wrapped)
        })
    }

    /// La ligne absolue continue la précédente.
    pub fn absolute_line_is_continued(&self, abs: i64) -> bool {
        self.absolute_line_wraps(abs - 1)
    }

    /// Texte de la ligne `y` de la grille affichée.
    pub fn line_text(&self, y: usize) -> String {
        line::line_as_string(self.linebuf().line(y), &self.store.text)
    }

    /// Largeur de la cellule (0 pour la suite d'un caractère large).
    pub fn cell_width_at(&self, y: usize, x: usize) -> usize {
        let c = &self.linebuf().line(y)[x];
        if !c.is_multicell() {
            1
        } else if c.x == 0 {
            c.width as usize
        } else {
            0
        }
    }

    /// Style d'une cellule de la grille affichée.
    pub fn cell_style(&self, y: usize, x: usize) -> CellStyle {
        *self.store.styles.get(self.linebuf().line(y)[x].style)
    }

    /// Drapeaux du protocole clavier en vigueur.
    pub fn key_encoding_flags(&self) -> u8 {
        let flags = if self.on_alt {
            &self.alt_key_flags
        } else {
            &self.main_key_flags
        };
        flags
            .iter()
            .rev()
            .find(|f| *f & 0x80 != 0)
            .map_or(0, |f| f & 0x7f)
    }

    fn key_flags_mut(&mut self) -> &mut [u8; 8] {
        if self.on_alt {
            &mut self.alt_key_flags
        } else {
            &mut self.main_key_flags
        }
    }

    fn tabstops(&mut self) -> &mut Vec<bool> {
        if self.on_alt {
            &mut self.alt_tabstops
        } else {
            &mut self.main_tabstops
        }
    }

    fn cursor_style_idx(&mut self) -> u32 {
        let st = self.cursor.style;
        self.store.styles.intern(&st)
    }

    fn write_csi(&mut self, s: &str) {
        self.response.extend_from_slice(b"\x1b[");
        self.response.extend_from_slice(s.as_bytes());
    }

    fn write_osc(&mut self, s: &str) {
        self.response.extend_from_slice(b"\x1b]");
        self.response.extend_from_slice(s.as_bytes());
        self.response.extend_from_slice(b"\x1b\\");
    }

    fn write_apc(&mut self, s: &str) {
        self.response.extend_from_slice(b"\x1b_");
        self.response.extend_from_slice(s.as_bytes());
        self.response.extend_from_slice(b"\x1b\\");
    }

    /// Début de la saisie de la commande à l'invite (OSC 133 ; B) : ligne
    /// absolue et colonne. `None` sans intégration du shell, pendant qu'une
    /// commande tourne, ou sur l'écran alternatif.
    pub fn input_start(&self) -> Option<(i64, usize)> {
        self.input_start.filter(|_| self.is_main_screen())
    }

    /// Une commande est en cours (entre OSC 133 ; C et D).
    pub fn command_running(&self) -> bool {
        self.command_running
    }

    fn write_dcs(&mut self, s: &str) {
        self.response.extend_from_slice(b"\x1bP");
        self.response.extend_from_slice(s.as_bytes());
        self.response.extend_from_slice(b"\x1b\\");
    }

    fn cursor_within_margins(&self) -> bool {
        self.margin_top <= self.cursor.y && self.cursor.y <= self.margin_bottom
    }

    // Curseur {{{

    pub fn ensure_bounds(&mut self, force_use_margins: bool, in_margins: bool) {
        let (top, bottom) = if in_margins && (force_use_margins || self.modes.decom) {
            (self.margin_top, self.margin_bottom)
        } else {
            (0, self.lines - 1)
        };
        self.cursor.x = self.cursor.x.min(self.columns - 1);
        self.cursor.y = self.cursor.y.clamp(top, bottom);
    }

    pub fn cursor_position(&mut self, line: u32, column: u32) {
        let in_margins = self.cursor_within_margins();
        let mut line = line.max(1) as usize - 1;
        let column = column.max(1) as usize - 1;
        if self.modes.decom {
            line = (line + self.margin_top).clamp(self.margin_top, self.margin_bottom);
        }
        self.cursor.x = column;
        self.cursor.y = line;
        self.ensure_bounds(false, in_margins);
    }

    /// Déplace le curseur de `count` colonnes (`move_direction` > 0 : vers la
    /// droite), en remontant d'une ligne si permis.
    pub fn cursor_move(
        &mut self,
        count: u32,
        move_direction: i32,
        allow_move_to_previous_line: bool,
    ) {
        let mut count = count.max(1) as usize;
        let in_margins = self.cursor_within_margins();
        if move_direction > 0 {
            self.cursor.x = self.cursor.x.saturating_add(count);
            self.ensure_bounds(false, in_margins);
            return;
        }
        let top = if in_margins && self.modes.decom {
            self.margin_top
        } else {
            0
        };
        while count > 0 {
            if count <= self.cursor.x {
                self.cursor.x -= count;
                count = 0;
            } else if self.cursor.x > 0 {
                count -= self.cursor.x;
                self.cursor.x = 0;
            } else if self.cursor.y == top || !allow_move_to_previous_line {
                count = 0;
            } else {
                count -= 1;
                self.cursor.y -= 1;
                self.cursor.x = self.columns - 1;
            }
        }
    }

    pub fn cursor_up(&mut self, count: u32, do_carriage_return: bool, move_direction: i32) {
        let in_margins = self.cursor_within_margins();
        let count = count.max(1) as usize;
        if move_direction < 0 {
            self.cursor.y = self.cursor.y.saturating_sub(count);
        } else {
            self.cursor.y = self.cursor.y.saturating_add(count);
        }
        if do_carriage_return {
            self.cursor.x = 0;
        }
        self.ensure_bounds(true, in_margins);
    }

    pub fn carriage_return(&mut self) {
        self.cursor.x = 0;
    }

    pub fn backspace(&mut self) {
        self.cursor_move(1, -1, true);
    }

    pub fn linefeed(&mut self) {
        let in_margins = self.cursor_within_margins();
        self.index_down();
        if self.modes.lnm {
            self.carriage_return();
        }
        self.ensure_bounds(false, in_margins);
    }

    fn continue_to_next_line(&mut self) {
        let y = self.cursor.y;
        if let Some(c) = self.lb().line_mut(y).last_mut() {
            c.set_next_char_was_wrapped(true);
        }
        self.cursor.x = 0;
        self.linefeed();
    }

    // }}}

    // Défilement {{{

    /// Fait monter la zone de défilement d'une ligne ; la ligne du haut part
    /// dans l'historique si la zone commence en haut de l'écran principal.
    fn index_up(&mut self) {
        let (top, bottom) = (self.margin_top, self.margin_bottom);
        let add_to_history = !self.on_alt && top == 0;
        self.nuke_multiline_chars_torn(top, bottom);
        self.lb().index(top, bottom);
        if add_to_history {
            self.scrolled_total += 1;
            // Écran principal : la ligne va droit dans l'historique.
            let attrs = self.main.attrs(bottom);
            if self.history.push(self.main.line(bottom), attrs)
                && self.scrolled_by > 0
                && self.scrolled_by < self.history.count()
            {
                self.scrolled_by += 1;
            }
        }
        self.lb().clear_line(bottom, true);
        self.scroll_graphics(-1, add_to_history);
    }

    fn index_down_region(&mut self, fill: Option<(Vec<Cell>, LineAttrs)>) {
        let (top, bottom) = (self.margin_top, self.margin_bottom);
        self.lb().reverse_index(top, bottom);
        let from_history = fill.is_some();
        match fill {
            Some((cells, attrs)) => self.lb().set_line(top, &cells, attrs),
            None => self.lb().clear_line(top, true),
        }
        self.scroll_graphics(1, from_history);
    }

    /// IND : descend d'une ligne, en faisant défiler en bas de la zone.
    pub fn index_down(&mut self) {
        if self.cursor.y == self.margin_bottom {
            self.index_up();
        } else {
            self.cursor_up(1, false, 1);
        }
    }

    /// Les caractères agrandis sur plusieurs lignes ne survivent pas à un
    /// défilement qui les coupe (protocole de taille de texte, étape 4) :
    /// rien à faire tant que seuls les caractères larges d'une ligne existent.
    fn nuke_multiline_chars_torn(&mut self, _top: usize, _bottom: usize) {}

    /// SU : fait monter la zone de `count` lignes sans bouger le curseur.
    pub fn scroll(&mut self, count: u32) {
        let count = (count as usize).min(self.lines);
        for _ in 0..count {
            self.index_up();
        }
    }

    fn reverse_scroll_impl(&mut self, count: u32, fill_from_scrollback: bool) {
        let fill = fill_from_scrollback && !self.on_alt && self.margin_top == 0;
        let count = if fill {
            (count as usize).min(self.lines.max(self.history.count()))
        } else {
            (count as usize).min(self.lines)
        };
        for _ in 0..count {
            let line = if fill { self.history.pop() } else { None };
            if line.is_some() {
                self.scrolled_total -= 1;
            }
            if line.is_some() && self.scrolled_by > 0 {
                self.scrolled_by -= 1;
            }
            self.index_down_region(line);
        }
    }

    // }}}

    // Caractères larges {{{

    /// Efface (en blanc, ou en espaces) le caractère multicell qui couvre la
    /// colonne `x` de la ligne `y`.
    fn nuke_multicell_char_at(&mut self, y: usize, x: usize, replace_with_spaces: bool) {
        let columns = self.columns;
        let cells = self.lb().line_mut(y);
        let c = cells[x];
        if !c.is_multicell() {
            return;
        }
        let start = x.saturating_sub(c.x as usize);
        let span = (c.width as usize * c.scale.max(1) as usize).max(1);
        let end = (start + span).min(columns);
        let text = c.raw_text();
        for cell in &mut cells[start..end] {
            if cell.is_multicell() && cell.raw_text() == text {
                let style = cell.style;
                *cell = Cell::blank(style);
                if replace_with_spaces {
                    cell.set_char(' ' as u32);
                }
            }
        }
    }

    /// Efface les caractères multicell qui touchent `[start, end)`.
    fn nuke_multicell_chars_in_range(
        &mut self,
        y: usize,
        start: usize,
        end: usize,
        replace_with_spaces: bool,
    ) {
        let end = end.min(self.columns);
        for x in start..end {
            if self.linebuf().line(y)[x].is_multicell() {
                self.nuke_multicell_char_at(y, x, replace_with_spaces);
            }
        }
    }

    /// Efface les morceaux de caractères multicell laissés par un décalage.
    fn nuke_incomplete_multicell_chars(&mut self, y: usize, replace_with_spaces: bool) {
        fix_incomplete_multicell_chars(self.lb().line_mut(y), replace_with_spaces);
    }

    // }}}

    // Dessin {{{

    /// Cellule qui précède le curseur sur sa ligne (début du caractère), à
    /// laquelle se rattachent les marques combinantes.
    fn prev_cell_x(&self) -> Option<usize> {
        if self.cursor.x == 0 || self.cursor.y >= self.lines {
            return None;
        }
        let x = self.cursor.x.min(self.columns) - 1;
        let c = &self.linebuf().line(self.cursor.y)[x];
        let start = if c.is_multicell() {
            x.saturating_sub(c.x as usize)
        } else {
            x
        };
        self.linebuf().line(self.cursor.y)[start]
            .has_text()
            .then_some(start)
    }

    fn cell_string(&self, y: usize, x: usize, out: &mut String) {
        let mut lc = Vec::new();
        line::cell_text(&self.linebuf().line(y)[x], &self.store.text, &mut lc);
        out.clear();
        out.extend(lc.iter().filter_map(|&c| char::from_u32(c)));
    }

    /// `ch` prolonge le graphème de la cellule `x` (UAX 29).
    fn extends_grapheme(&self, x: usize, ch: char, scratch: &mut String) -> bool {
        self.cell_string(self.cursor.y, x, scratch);
        if scratch.is_empty() {
            return false;
        }
        let at = scratch.len();
        scratch.push(ch);
        let mut gc = GraphemeCursor::new(at, scratch.len(), true);
        !matches!(gc.is_boundary(scratch, 0), Ok(true))
    }

    fn add_combining_char(&mut self, x: usize, ch: u32) {
        let y = self.cursor.y;
        let (lb, text) = if self.on_alt {
            (&mut self.alt, &mut self.store.text)
        } else {
            (&mut self.main, &mut self.store.text)
        };
        let cells = lb.line_mut(y);
        let c = cells[x];
        let mut lc = Vec::new();
        line::cell_text(&c, text, &mut lc);
        if lc.len() >= MAX_NUM_CODEPOINTS_PER_CELL {
            return;
        }
        lc.push(ch);
        let idx = text.get_or_insert(&lc);
        let span = if c.is_multicell() {
            (c.width as usize * c.scale.max(1) as usize).max(1)
        } else {
            1
        };
        for cell in cells.iter_mut().skip(x).take(span) {
            cell.set_text_index(idx);
        }
        // VS16 : présentation emoji, le caractère devient large s'il y a la
        // place.
        if ch == VS16
            && !c.is_multicell()
            && c.single_char().is_some_and(|b| char_width(b) == Some(1))
        {
            let s: String = lc.iter().filter_map(|&c| char::from_u32(c)).collect();
            if unicode_width::UnicodeWidthStr::width(s.as_str()) == 2 && x + 1 < self.columns {
                self.write_wide(y, x, idx, true);
                if self.cursor.x == x + 1 {
                    self.cursor.x = x + 2;
                }
            }
        }
    }

    /// Écrit un caractère large (deux cellules) en `x` ; `is_index` : `ch`
    /// est un index du cache de texte.
    fn write_wide(&mut self, y: usize, x: usize, ch: u32, is_index: bool) {
        if self.linebuf().line(y)[x + 1].is_multicell() {
            self.nuke_multicell_char_at(y, x + 1, true);
        }
        let style = self.linebuf().line(y)[x].style;
        let link = self.linebuf().line(y)[x].hyperlink;
        let cells = self.lb().line_mut(y);
        for (i, cell) in cells[x..x + 2].iter_mut().enumerate() {
            *cell = Cell::blank(style);
            if is_index {
                cell.set_text_index(ch);
            } else {
                cell.set_char(ch);
            }
            cell.hyperlink = link;
            cell.set_multicell(true);
            cell.set_natural_width(true);
            cell.width = 2;
            cell.scale = 1;
            cell.x = i as u8;
        }
    }

    fn draw_control_char(&mut self, ch: u32) {
        match ch {
            BEL => self.events.push(ScreenEvent::Bell),
            BS => self.backspace(),
            HT => {
                if self.cursor.x >= self.columns {
                    if self.modes.decawm {
                        // xterm jette la tabulation dans ce cas.
                        self.continue_to_next_line();
                    } else {
                        self.cursor.x = self.columns - 1;
                        self.tab();
                    }
                } else {
                    self.tab();
                }
            }
            SI => self.change_charset(0),
            SO => self.change_charset(1),
            LF | VT | FF => self.linefeed(),
            CR => self.carriage_return(),
            _ => {}
        }
    }

    /// Dessine du texte (caractères de contrôle C0 compris).
    pub fn draw(&mut self, chars: &[u32]) {
        let style = self.cursor_style_idx();
        let link = self.active_hyperlink;
        let mut scratch = String::new();
        let mut i = 0;
        while i < chars.len() {
            let raw = chars[i];
            // Chemin rapide : suite d'ASCII imprimable, sans jeu de caractères
            // ni insertion, sur des cellules sans caractère large (comme kitty).
            if (0x20..0x7f).contains(&raw)
                && self.charsets.g[self.charsets.current].is_none()
                && !self.modes.irm
                && self.cursor.x < self.columns
            {
                let (x, y) = (self.cursor.x, self.cursor.y);
                let room = self.columns - x;
                let run = chars[i..]
                    .iter()
                    .take(room)
                    .position(|c| !(0x20..0x7f).contains(c))
                    .unwrap_or(room.min(chars.len() - i));
                let cells = self.lb().line_mut(y);
                let n = cells[x..x + run]
                    .iter()
                    .position(Cell::is_multicell)
                    .unwrap_or(run);
                if n > 0 {
                    for (cell, &c) in cells[x..x + n].iter_mut().zip(&chars[i..i + n]) {
                        *cell = Cell::blank(style);
                        cell.set_char(c);
                        cell.hyperlink = link;
                    }
                    self.last_graphic_char = chars[i + n - 1];
                    self.cursor.x += n;
                    i += n;
                    continue;
                }
            }
            i += 1;
            let ch = self.charsets.map(raw);
            if ch < 0x20 {
                self.draw_control_char(ch);
                continue;
            }
            let Some(mut width) = char_width(ch) else {
                continue;
            };
            let c = char::from_u32(ch).unwrap_or('\u{fffd}');
            // Graphème en cours : rattaché à la cellule précédente.
            if ch >= 0x7f
                && let Some(px) = self.prev_cell_x()
                && (width == 0 || self.extends_grapheme(px, c, &mut scratch))
            {
                self.add_combining_char(px, ch);
                continue;
            }
            if width == 0 {
                // Sans cellule où se rattacher : une marque d'espacement prend
                // une cellule, les autres sont perdues.
                if unicode_width::UnicodeWidthStr::width(c.encode_utf8(&mut [0; 4]) as &str) == 0 {
                    continue;
                }
                width = 1;
            }
            if self.cursor.x < self.columns
                && self.linebuf().line(self.cursor.y)[self.cursor.x].is_multicell()
            {
                let (y, x) = (self.cursor.y, self.cursor.x);
                let inside = self.linebuf().line(y)[x].x != 0;
                self.nuke_multicell_char_at(y, x, inside);
            }
            self.last_graphic_char = ch;
            if self.columns < self.cursor.x + width {
                if width > self.columns {
                    continue;
                }
                if self.modes.decawm {
                    self.continue_to_next_line();
                } else {
                    self.cursor.x = self.columns - width;
                }
                if self.linebuf().line(self.cursor.y)[self.cursor.x].is_multicell() {
                    let (y, x) = (self.cursor.y, self.cursor.x);
                    let inside = self.linebuf().line(y)[x].x != 0;
                    self.nuke_multicell_char_at(y, x, inside);
                }
            }
            let (x, y) = (self.cursor.x, self.cursor.y);
            if self.modes.irm {
                self.insert_chars_at(x, width, y, true);
            }
            let cells = self.lb().line_mut(y);
            cells[x] = Cell::blank(style);
            cells[x].set_char(ch);
            cells[x].hyperlink = link;
            if ch == PLACEHOLDER {
                self.lb().attrs_mut(y).has_image_placeholders = true;
            }
            if width == 2 {
                self.write_wide(y, x, ch, false);
            }
            self.cursor.x += width;
        }
    }

    // }}}

    // Tabulations {{{

    pub fn tab(&mut self) {
        let x = self.cursor.x;
        let found = {
            let stops = self.tabstops();
            (x + 1..stops.len()).find(|&i| stops[i])
        }
        .unwrap_or(self.columns - 1);
        if found == x {
            return;
        }
        if x < self.columns {
            let y = self.cursor.y;
            let diff = found - x;
            let ok = self.linebuf().line(y)[x..found]
                .iter()
                .all(|c| !c.has_text() || c.single_char() == Some(' ' as u32));
            if ok {
                let idx = self
                    .store
                    .text
                    .get_or_insert(&['\t' as u32, (diff - 1) as u32]);
                let cells = self.lb().line_mut(y);
                for c in &mut cells[x..found] {
                    c.set_char(' ' as u32);
                }
                cells[x].set_text_index(idx);
            }
        }
        self.cursor.x = found;
    }

    // }}}

    // Effacements et insertions {{{

    fn insert_chars_at(&mut self, at: usize, num: usize, y: usize, replace_with_spaces: bool) {
        // Le caractère coupé à gauche de `at` disparaît.
        if at < self.columns
            && self.linebuf().line(y)[at].is_multicell()
            && self.linebuf().line(y)[at].x > 0
        {
            self.nuke_multicell_char_at(y, at, replace_with_spaces);
        }
        let columns = self.columns;
        let cells = self.lb().line_mut(y);
        if at + num < columns {
            cells.copy_within(at..columns - num, at + num);
        }
        self.nuke_incomplete_multicell_chars(y, replace_with_spaces);
    }

    fn remove_chars_at(&mut self, at: usize, num: usize, y: usize, replace_with_spaces: bool) {
        if at < self.columns
            && self.linebuf().line(y)[at].is_multicell()
            && self.linebuf().line(y)[at].x > 0
        {
            self.nuke_multicell_char_at(y, at, replace_with_spaces);
        }
        let columns = self.columns;
        let cells = self.lb().line_mut(y);
        cells.copy_within(at + num..columns, at);
        self.nuke_incomplete_multicell_chars(y, replace_with_spaces);
    }

    fn erase_cells(&mut self, y: usize, at: usize, num: usize, private: bool) {
        self.nuke_multicell_chars_in_range(y, at, at + num, false);
        if private {
            line::clear_text(self.lb().line_mut(y), at, num, 0);
        } else {
            let style = self.cursor_style_idx();
            line::apply_style(self.lb().line_mut(y), at, num, style, true);
        }
    }

    pub fn erase_in_line_impl(&mut self, how: u32, private: bool) {
        let (s, n) = match how {
            0 => (self.cursor.x, self.columns.saturating_sub(self.cursor.x)),
            1 => (0, self.cursor.x + 1),
            2 => (0, self.columns),
            _ => (0, 0),
        };
        if n > 0 {
            let y = self.cursor.y;
            self.erase_cells(y, s, n, private);
        }
    }

    pub fn erase_in_display_impl(&mut self, mut how: u32, private: bool) {
        let (a, b) = match how {
            0 => (self.cursor.y + 1, self.lines),
            1 => (0, self.cursor.y),
            22 => {
                self.move_into_scrollback();
                how = 2;
                (0, self.lines)
            }
            2 | 3 => (0, self.lines),
            _ => return,
        };
        if how >= 2 {
            self.bump_generation();
            self.graphics_mut().clear(how == 3);
        }
        if b > a {
            if private {
                for y in a..b {
                    let columns = self.columns;
                    line::clear_text(self.lb().line_mut(y), 0, columns, 0);
                    if let Some(c) = self.lb().line_mut(y).last_mut() {
                        c.set_next_char_was_wrapped(false);
                    }
                    *self.lb().attrs_mut(y) = LineAttrs::default();
                }
            } else {
                let style = self.cursor_style_idx();
                for y in a..b {
                    self.lb().fill_line(y, style);
                }
            }
        }
        if how < 2 {
            self.erase_in_line_impl(how, private);
            if how == 1 {
                let y = self.cursor.y;
                let attrs = self.lb().attrs_mut(y);
                *attrs = LineAttrs {
                    has_image_placeholders: attrs.has_image_placeholders,
                    ..LineAttrs::default()
                };
            }
        }
        if how == 3 && !self.on_alt {
            self.history.clear();
            self.scrolled_by = 0;
        }
    }

    /// ED 22 : pousse le contenu de l'écran principal dans l'historique.
    fn move_into_scrollback(&mut self) {
        if self.on_alt || self.margin_top != 0 || self.margin_bottom != self.lines - 1 {
            return;
        }
        let mut n = self.lines;
        while n > 0 && line::xlimit(self.linebuf().line(n - 1)) == 0 {
            n -= 1;
        }
        let saved = self.margin_bottom;
        while n > 0 {
            self.margin_bottom = n - 1;
            self.index_up();
            n -= 1;
        }
        self.margin_bottom = saved;
    }

    // }}}

    // Redimensionnement {{{

    /// Change la taille de l'écran : l'historique et l'écran principal sont
    /// réagencés à la nouvelle largeur, le curseur suit son texte.
    pub fn resize(&mut self, lines: usize, columns: usize) {
        let (lines, columns) = (lines.max(1), columns.max(1));
        if lines == self.lines && columns == self.columns {
            return;
        }
        self.bump_generation();
        // Les lignes se replient : la marque de début de saisie ne vaut plus.
        self.input_start = None;
        // Écran principal et historique.
        let mut rows: Vec<Row> = (0..self.history.count())
            .rev()
            .map(|i| Row {
                cells: self.history.line(i).to_vec(),
                attrs: self.history.attrs(i),
                from_history: true,
            })
            .collect();
        let hist_n = rows.len();
        let mut tracked = Vec::new();
        if !self.on_alt {
            tracked.push(Tracked {
                row: self.cursor.y,
                x: self.cursor.x,
            });
        }
        if self.main_savepoint.valid {
            let c = self.main_savepoint.cursor;
            tracked.push(Tracked { row: c.y, x: c.x });
        }
        let last_content = (0..self.lines)
            .rev()
            .find(|&y| line::xlimit(self.main.line(y)) > 0);
        let last_row = tracked
            .iter()
            .map(|t| t.row)
            .chain(last_content)
            .max()
            .unwrap_or(0)
            .min(self.lines - 1);
        for y in 0..=last_row {
            rows.push(Row {
                cells: self.main.line(y).to_vec(),
                attrs: self.main.attrs(y),
                from_history: false,
            });
        }
        for t in &mut tracked {
            t.row += hist_n;
        }
        let rw = rewrap(rows, columns, &tracked);
        let first_screen = rw
            .rows
            .iter()
            .position(|r| !r.from_history)
            .unwrap_or(rw.rows.len());
        let screen_len = rw.rows.len() - first_screen;
        let start = if screen_len > lines {
            rw.rows.len() - lines
        } else if self.fill_enlarged_window {
            first_screen - (lines - screen_len).min(first_screen)
        } else {
            first_screen
        };
        let mut history = HistoryBuf::new(self.history.ynum(), columns);
        for r in &rw.rows[..start] {
            history.push(&r.cells, r.attrs);
        }
        let mut main = LineBuf::new(lines, columns);
        for (y, r) in rw.rows[start..].iter().take(lines).enumerate() {
            main.set_line(y, &r.cells, r.attrs);
        }
        let place = |(row, col): (usize, usize), c: &mut Cursor| {
            c.y = row.saturating_sub(start).min(lines - 1);
            c.x = col.min(columns);
        };
        let mut it = rw.tracked.into_iter();
        if !self.on_alt
            && let Some(p) = it.next()
        {
            place(p, &mut self.cursor);
        }
        if self.main_savepoint.valid
            && let Some(p) = it.next()
        {
            place(p, &mut self.main_savepoint.cursor);
        }
        self.history = history;
        self.main = main;
        // Les images suivent les lignes passées dans l'historique ou
        // redescendues ; si le texte est replié autrement, seulement ces
        // dernières, comme kitty.
        if columns == self.columns || start < first_screen {
            self.main_graphics.shift(first_screen as i64 - start as i64);
        }

        // Écran alternatif : recopié, les programmes le redessinent.
        let mut alt = LineBuf::new(lines, columns);
        for y in 0..lines.min(self.lines) {
            alt.set_line(y, self.alt.line(y), self.alt.attrs(y));
            fix_incomplete_multicell_chars(alt.line_mut(y), false);
        }
        self.alt = alt;
        let clamp = |c: &mut Cursor| {
            c.y = c.y.min(lines - 1);
            c.x = c.x.min(columns);
        };
        clamp(&mut self.alt_savepoint.cursor);
        if self.on_alt {
            clamp(&mut self.cursor);
        }

        let keep = |old: &[bool]| -> Vec<bool> {
            (0..columns)
                .map(|i| old.get(i).copied().unwrap_or(i % 8 == 0))
                .collect()
        };
        self.main_tabstops = keep(&self.main_tabstops);
        self.alt_tabstops = keep(&self.alt_tabstops);
        self.lines = lines;
        self.columns = columns;
        self.margin_top = 0;
        self.margin_bottom = lines - 1;
        self.scrolled_by = 0;
    }

    // }}}

    // Modes {{{

    fn set_mode_from_const(&mut self, m: u32, val: bool) {
        use mode::*;
        let md = &mut self.modes;
        match m {
            LNM => md.lnm = val,
            IRM => md.irm = val,
            BDSM => md.bdsm = val,
            PASTE_EVENTS => md.paste_events = val,
            DECARM => md.decarm = val,
            BRACKETED_PASTE => md.bracketed_paste = val,
            FOCUS_TRACKING => md.focus_tracking = val,
            COLOR_PREFERENCE_NOTIFICATION => md.color_preference_notification = val,
            HANDLE_TERMIOS_SIGNALS => md.handle_termios_signals = val,
            MOUSE_BUTTON_TRACKING => {
                md.mouse_tracking = if val {
                    MouseTracking::Button
                } else {
                    MouseTracking::None
                }
            }
            MOUSE_MOTION_TRACKING => {
                md.mouse_tracking = if val {
                    MouseTracking::Motion
                } else {
                    MouseTracking::None
                }
            }
            MOUSE_MOVE_TRACKING => {
                md.mouse_tracking = if val {
                    MouseTracking::Any
                } else {
                    MouseTracking::None
                }
            }
            MOUSE_UTF8_MODE => {
                md.mouse_protocol = if val {
                    MouseProtocol::Utf8
                } else {
                    MouseProtocol::Normal
                }
            }
            MOUSE_SGR_MODE => {
                md.mouse_protocol = if val {
                    MouseProtocol::Sgr
                } else {
                    MouseProtocol::Normal
                }
            }
            MOUSE_SGR_PIXEL_MODE => {
                md.mouse_protocol = if val {
                    MouseProtocol::SgrPixel
                } else {
                    MouseProtocol::Normal
                }
            }
            MOUSE_URXVT_MODE => {
                md.mouse_protocol = if val {
                    MouseProtocol::Urxvt
                } else {
                    MouseProtocol::Normal
                }
            }
            DETAILED_MOUSE_EVENTS => md.detailed_mouse_events = val,
            DECSCLM | DECNRCM => {}
            BIDI_AUTODETECT => md.bidi_autodetect = val,
            DECCKM => md.decckm = val,
            DECTCEM => md.dectcem = val,
            DECSCNM => md.decscnm = val,
            DECOM => {
                md.decom = val;
                self.cursor_position(1, 1);
            }
            DECAWM => md.decawm = val,
            DECCOLM => {
                md.deccolm = val;
                if val {
                    self.erase_in_display_impl(2, false);
                    self.cursor_position(1, 1);
                }
            }
            CONTROL_CURSOR_BLINK => self.cursor.non_blinking = !val,
            SAVE_CURSOR => self.save_cursor_impl(),
            TOGGLE_ALT_SCREEN_1 | TOGGLE_ALT_SCREEN_2 | ALTERNATE_SCREEN => {
                if val != self.on_alt {
                    let full = m == ALTERNATE_SCREEN;
                    self.toggle_screen_buffer(full, full);
                }
            }
            PENDING_UPDATE => {
                if self.pending_update == val {
                    self.events.push(ScreenEvent::ParseError(format!(
                        "Pending mode change to already current mode ({}) requested. Either pending mode expired or there is an application bug.",
                        val as u8
                    )));
                }
                self.pending_update = val;
            }
            INBAND_RESIZE_NOTIFICATION => {
                md.inband_resize_notification = val;
                if val {
                    self.events.push(ScreenEvent::ResizeNotificationRequested);
                }
            }
            VISIBILITY_REPORTS => {
                md.visibility_reports = val;
                if val {
                    self.send_visibility_report();
                }
            }
            _ => {
                let private = m >= 1 << 5;
                let n = if private { m >> 5 } else { m };
                self.events.push(ScreenEvent::ParseError(format!(
                    "[PARSE ERROR] Unsupported screen mode:  {n} {}",
                    if private { "(private)" } else { "" }
                )));
            }
        }
    }

    fn send_visibility_report(&mut self) {
        // L'écran ne sait pas s'il est visible : il se dit visible.
        self.write_csi("?999;1n");
    }

    fn copy_specific_mode(&mut self, m: u32, from_saved: bool) {
        use mode::*;
        let (src, dest) = if from_saved {
            (self.saved_modes, self.modes)
        } else {
            (self.modes, self.saved_modes)
        };
        let mut d = dest;
        match m {
            LNM => d.lnm = src.lnm,
            IRM => d.irm = src.irm,
            DECARM => d.decarm = src.decarm,
            BRACKETED_PASTE => d.bracketed_paste = src.bracketed_paste,
            FOCUS_TRACKING => d.focus_tracking = src.focus_tracking,
            COLOR_PREFERENCE_NOTIFICATION => {
                d.color_preference_notification = src.color_preference_notification
            }
            PASTE_EVENTS => d.paste_events = src.paste_events,
            DETAILED_MOUSE_EVENTS => d.detailed_mouse_events = src.detailed_mouse_events,
            INBAND_RESIZE_NOTIFICATION => {
                d.inband_resize_notification = src.inband_resize_notification
            }
            VISIBILITY_REPORTS => d.visibility_reports = src.visibility_reports,
            DECCKM => d.decckm = src.decckm,
            DECTCEM => d.dectcem = src.dectcem,
            DECAWM => d.decawm = src.decawm,
            MOUSE_BUTTON_TRACKING | MOUSE_MOTION_TRACKING | MOUSE_MOVE_TRACKING => {
                d.mouse_tracking = src.mouse_tracking
            }
            MOUSE_UTF8_MODE | MOUSE_SGR_MODE | MOUSE_URXVT_MODE => {
                d.mouse_protocol = src.mouse_protocol
            }
            DECSCNM => d.decscnm = src.decscnm,
            BDSM => d.bdsm = src.bdsm,
            BIDI_AUTODETECT => d.bidi_autodetect = src.bidi_autodetect,
            DECOM | DECCOLM => {
                let v = if m == DECOM { src.decom } else { src.deccolm };
                if from_saved {
                    self.set_mode_from_const(m, v);
                    return;
                }
                if m == DECOM {
                    d.decom = v;
                } else {
                    d.deccolm = v;
                }
            }
            _ => return,
        }
        if from_saved {
            self.modes = d;
        } else {
            self.saved_modes = d;
        }
    }

    const SAVED_MODES: [u32; 18] = [
        mode::LNM,
        mode::IRM,
        mode::DECARM,
        mode::BRACKETED_PASTE,
        mode::FOCUS_TRACKING,
        mode::COLOR_PREFERENCE_NOTIFICATION,
        mode::INBAND_RESIZE_NOTIFICATION,
        mode::VISIBILITY_REPORTS,
        mode::PASTE_EVENTS,
        mode::DETAILED_MOUSE_EVENTS,
        mode::DECCKM,
        mode::DECTCEM,
        mode::DECAWM,
        mode::MOUSE_BUTTON_TRACKING,
        mode::MOUSE_UTF8_MODE,
        mode::DECSCNM,
        mode::BDSM,
        mode::BIDI_AUTODETECT,
    ];

    fn private_mode(m: u32, private: bool) -> u32 {
        if private { m << 5 } else { m }
    }

    pub fn toggle_screen_buffer(&mut self, save_cursor: bool, clear_alt_screen: bool) {
        self.active_hyperlink = 0;
        self.bump_generation();
        if !self.on_alt {
            if clear_alt_screen {
                self.alt.clear();
                self.alt_graphics.clear(true);
            }
            if save_cursor {
                self.save_cursor_impl();
            }
            self.on_alt = true;
            self.cursor_position(1, 1);
            self.cursor = Cursor {
                x: self.cursor.x,
                y: self.cursor.y,
                ..Cursor::default()
            };
        } else {
            self.on_alt = false;
            if save_cursor {
                self.restore_cursor_impl();
            }
        }
        self.scrolled_by = 0;
    }

    // }}}

    // Sauvegarde du curseur {{{

    fn save_cursor_impl(&mut self) {
        let sp = Savepoint {
            cursor: self.cursor,
            decom: self.modes.decom,
            decawm: self.modes.decawm,
            decscnm: self.modes.decscnm,
            charsets: self.charsets,
            valid: true,
        };
        if self.on_alt {
            self.alt_savepoint = sp;
        } else {
            self.main_savepoint = sp;
        }
    }

    fn restore_cursor_impl(&mut self) {
        let sp = if self.on_alt {
            self.alt_savepoint
        } else {
            self.main_savepoint
        };
        if !sp.valid {
            self.cursor_position(1, 1);
            self.set_mode_from_const(mode::DECOM, false);
            self.set_mode_from_const(mode::DECSCNM, false);
            self.charsets = Charsets::default();
        } else {
            self.set_mode_from_const(mode::DECOM, sp.decom);
            self.set_mode_from_const(mode::DECAWM, sp.decawm);
            self.set_mode_from_const(mode::DECSCNM, sp.decscnm);
            self.cursor = sp.cursor;
            self.charsets = sp.charsets;
            self.ensure_bounds(false, false);
        }
    }

    // }}}

    fn change_charset(&mut self, which: usize) {
        self.charsets.current = which.min(1);
    }

    fn do_reset(&mut self, hard: bool) {
        self.bump_generation();
        if hard && self.on_alt {
            self.toggle_screen_buffer(true, true);
        }
        self.main_key_flags = [0; 8];
        self.alt_key_flags = [0; 8];
        self.last_graphic_char = 0;
        self.main_savepoint.valid = false;
        self.alt_savepoint.valid = false;
        if hard {
            self.lb().clear();
            self.history.clear();
            self.alt.clear();
            // Les images passées dans l'historique restent.
            self.main_graphics.clear(false);
            self.alt_graphics.clear(true);
            self.scrolled_by = 0;
            self.hyperlinks.clear();
        }
        self.colors.reset();
        self.command_running = false;
        self.input_start = None;
        self.modes = Modes::default();
        self.saved_modes = Modes::default();
        self.active_hyperlink = 0;
        self.charsets = Charsets::default();
        self.margin_top = 0;
        self.margin_bottom = self.lines - 1;
        self.main_tabstops = init_tabstops(self.columns);
        self.alt_tabstops = init_tabstops(self.columns);
        self.cursor = Cursor::default();
        self.cursor_position(1, 1);
        self.pending_update = false;
        self.events.push(ScreenEvent::Reset { hard });
    }

    fn apply_sgr_to_cells(
        &mut self,
        y: usize,
        x: usize,
        num: usize,
        params: &[i32],
        is_group: bool,
    ) {
        let (lb, styles) = if self.on_alt {
            (&mut self.alt, &mut self.store.styles)
        } else {
            (&mut self.main, &mut self.store.styles)
        };
        let cells = lb.line_mut(y);
        let end = (x + num).min(cells.len());
        let (mut last_old, mut last_new) = (u32::MAX, 0);
        for c in cells.get_mut(x..end).into_iter().flatten() {
            if c.style != last_old {
                let mut st = *styles.get(c.style);
                st.apply_sgr_to_region(params, is_group);
                last_old = c.style;
                last_new = styles.intern(&st);
            }
            c.style = last_new;
        }
    }

    fn select_graphic_rendition_region(&mut self, params: &[i32], is_group: bool, region: Region) {
        let mut r = region;
        if r.top == 0 {
            r.top = 1;
        }
        if r.left == 0 {
            r.left = 1;
        }
        if r.bottom == 0 {
            r.bottom = self.lines as u32;
        }
        if r.right == 0 {
            r.right = self.columns as u32;
        }
        if self.modes.decom {
            r.top += self.margin_top as u32;
            r.bottom += self.margin_top as u32;
        }
        let (top, left, bottom, right) = (
            r.top as usize - 1,
            r.left as usize - 1,
            r.bottom as usize - 1,
            r.right as usize - 1,
        );
        let columns = self.columns;
        let span = |x: usize, right: usize| {
            if right >= x {
                (right - x + 1).min(columns - x)
            } else {
                0
            }
        };
        if self.modes.decsace {
            let x = left.min(columns - 1);
            let num = span(x, right);
            for y in top..(bottom + 1).min(self.lines) {
                self.apply_sgr_to_cells(y, x, num, params, is_group);
            }
        } else if top == bottom {
            if top < self.lines {
                let x = left.min(columns - 1);
                let num = span(x, right);
                self.apply_sgr_to_cells(top, x, num, params, is_group);
            }
        } else {
            for y in top..(bottom + 1).min(self.lines) {
                let (x, num) = if y == top {
                    let x = left.min(columns - 1);
                    (x, columns - x)
                } else if y == bottom {
                    (0, (right + 1).min(columns))
                } else {
                    (0, columns)
                };
                self.apply_sgr_to_cells(y, x, num, params, is_group);
            }
        }
    }

    /// Réponse à XTGETTCAP pour une capacité terminfo (nom en hexadécimal).
    fn xtgettcap(&mut self, query: &[u8]) {
        for name_hex in query.split(|&b| b == b';') {
            let name = hex_decode(name_hex);
            let value = name.as_deref().and_then(terminfo_value);
            let hex = String::from_utf8_lossy(name_hex);
            match value {
                Some(v) => self.write_dcs(&format!("1+r{hex}={}", hex_encode(v.as_bytes()))),
                None => self.write_dcs(&format!("0+r{hex}")),
            }
        }
    }
}

fn hex_decode(h: &[u8]) -> Option<String> {
    if !h.len().is_multiple_of(2) {
        return None;
    }
    let bytes: Option<Vec<u8>> = h
        .chunks(2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Quelques capacités de la base terminfo `xterm-kitty`.
fn terminfo_value(name: &str) -> Option<&'static str> {
    Some(match name {
        "TN" | "name" => "xterm-kitty",
        "Co" | "colors" => "256",
        "RGB" => "8/8/8",
        "kind" => "\x1b[1;2B",
        "kri" => "\x1b[1;2A",
        "kcuu1" => "\x1bOA",
        "kcud1" => "\x1bOB",
        "kcuf1" => "\x1bOC",
        "kcub1" => "\x1bOD",
        "khome" => "\x1bOH",
        "kend" => "\x1bOF",
        "kbs" => "\x7f",
        "kdch1" => "\x1b[3~",
        "kich1" => "\x1b[2~",
        "kpp" => "\x1b[5~",
        "knp" => "\x1b[6~",
        "smcup" => "\x1b[?1049h",
        "rmcup" => "\x1b[?1049l",
        "setrgbf" => "\x1b[38:2:%p1%d:%p2%d:%p3%dm",
        "setrgbb" => "\x1b[48:2:%p1%d:%p2%d:%p3%dm",
        "Smulx" => "\x1b[4:%p1%dm",
        "Setulc" => "\x1b[58:2:%p1%{65536}%/%d:%p1%{256}%/%{255}%&%d:%p1%{255}%&%d%;m",
        "Ss" => "\x1b[%p1%d q",
        "Se" => "\x1b[2 q",
        "Sync" => "\x1b[?2026%?%p1%{1}%-%tl%eh%;",
        "fullkbd" => "",
        _ => return None,
    })
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// `%XX` → octet ; le reste tel quel.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let hex = |c: u8| (c as char).to_digit(16);
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    lossy(&out)
}

impl Handler for Screen {
    fn graphics_command(&mut self, payload: &[u8]) {
        self.run_graphics_command(payload);
    }
    fn report_error(&mut self, msg: &str) {
        self.events.push(ScreenEvent::ParseError(msg.to_owned()));
    }

    fn draw_text(&mut self, chars: &[u32]) {
        self.draw(chars);
    }
    fn reset(&mut self) {
        self.do_reset(true);
    }
    fn index(&mut self) {
        self.index_down();
    }
    fn nel(&mut self) {
        self.carriage_return();
        self.linefeed();
    }
    fn reverse_index(&mut self) {
        if self.cursor.y == self.margin_top {
            self.index_down_region(None);
        } else {
            self.cursor_up(1, false, -1);
        }
    }
    fn set_tab_stop(&mut self) {
        let x = self.cursor.x;
        if x < self.columns {
            self.tabstops()[x] = true;
        }
    }
    fn save_cursor(&mut self) {
        self.save_cursor_impl();
    }
    fn restore_cursor(&mut self) {
        self.restore_cursor_impl();
    }
    fn align(&mut self) {
        self.margin_top = 0;
        self.margin_bottom = self.lines - 1;
        self.cursor_position(1, 1);
        let columns = self.columns;
        let lines = self.lines;
        let lb = self.lb();
        for y in 0..lines {
            for c in lb.line_mut(y).iter_mut().take(columns) {
                *c = Cell::default();
                c.set_char('E' as u32);
            }
        }
    }
    fn designate_charset(&mut self, which: u32, charset: u32) {
        let which = which.min(1) as usize;
        self.charsets.g[which] = translation_table(charset);
    }

    fn set_title(&mut self, title: &[u8]) {
        self.events.push(ScreenEvent::Title(lossy(title)));
    }
    fn set_icon(&mut self, icon: &[u8]) {
        self.events.push(ScreenEvent::Icon(lossy(icon)));
    }
    fn set_color_table_color(&mut self, code: i32, payload: &[u8]) {
        let value = lossy(payload);
        let mut changed = false;
        if code == 4 {
            let parts: Vec<&str> = value.split(';').collect();
            if !parts.len().is_multiple_of(2) {
                return;
            }
            for pair in parts.chunks(2) {
                let Ok(i) = pair[0].parse::<u8>() else {
                    continue;
                };
                if pair[1] == "?" {
                    let c = self.colors.table(i);
                    self.write_osc(&format!("4;{i};{}", color_report(c)));
                } else if let Some(c) = parse_color(pair[1]) {
                    self.colors.set_table(i, Some(c));
                    changed = true;
                }
            }
        } else if code == 104 {
            if value.trim().is_empty() {
                self.colors.reset_table();
                changed = true;
            } else {
                for i in value.split(';').filter_map(|v| v.trim().parse::<u8>().ok()) {
                    self.colors.set_table(i, None);
                    changed = true;
                }
            }
        }
        if changed {
            self.events.push(ScreenEvent::ColorsChanged);
        }
    }
    fn set_dynamic_color(&mut self, code: i32, payload: &[u8]) {
        if code == 22 {
            // Forme du pointeur : tenue par l'application.
            return;
        }
        let value = lossy(payload);
        let mut changed = false;
        for (code, val) in (code..).zip(value.split(';')) {
            if let Some(d) = Dynamic::from_osc(code) {
                if val == "?" {
                    let c = self.colors.dynamic(d).unwrap_or(0);
                    self.write_osc(&format!("{code};{}", color_report(c)));
                } else {
                    let v = if code >= 100 { None } else { parse_color(val) };
                    self.colors.set_dynamic(d, v);
                    changed = true;
                }
            }
        }
        if changed {
            self.events.push(ScreenEvent::ColorsChanged);
        }
    }
    fn color_control(&mut self, _code: i32, payload: &[u8]) {
        self.events
            .push(ScreenEvent::ColorControl(payload.to_vec()));
    }
    fn process_cwd_notification(&mut self, _code: i32, payload: &[u8]) {
        self.events.push(ScreenEvent::Cwd(lossy(payload)));
    }
    fn set_active_hyperlink(&mut self, id: Option<&[u8]>, url: Option<&[u8]>) {
        self.active_hyperlink = match url {
            Some(u) => {
                let id = id.map(lossy);
                self.hyperlinks.get_or_insert(id.as_deref(), &lossy(u))
            }
            None => 0,
        };
    }
    fn desktop_notify(&mut self, code: i32, payload: &[u8]) {
        self.events.push(ScreenEvent::Notification {
            code,
            payload: payload.to_vec(),
        });
    }
    fn clipboard_control(&mut self, code: i32, payload: &[u8]) {
        self.events.push(ScreenEvent::Clipboard {
            code,
            payload: payload.to_vec(),
        });
    }
    fn shell_prompt_marking(&mut self, payload: &[u8]) {
        if self.cursor.y >= self.lines {
            return;
        }
        let y = self.cursor.y;
        let rest = lossy(&payload[1..]);
        match payload[0] {
            b'A' => {
                let secondary = rest.split(';').any(|t| t == "k=s");
                self.lb().attrs_mut(y).prompt_kind = if secondary {
                    PromptKind::SecondaryPrompt
                } else {
                    PromptKind::PromptStart
                };
                if !secondary {
                    self.command_running = false;
                    self.input_start = None;
                }
                self.events.push(ScreenEvent::PromptStart { secondary });
            }
            b'B' => {
                if self.is_main_screen() {
                    self.input_start = Some((self.scrolled_total + y as i64, self.cursor.x));
                }
            }
            b'C' => {
                self.lb().attrs_mut(y).prompt_kind = PromptKind::OutputStart;
                self.command_running = true;
                self.input_start = None;
                // `cmdline_url=` : encodé en pourcent (fish, HyprTerm) ;
                // `cmdline=` : tel que le shell l'a cité (kitty).
                let cmdline = match rest.strip_prefix(";cmdline_url=") {
                    Some(url) => percent_decode(url),
                    None => rest
                        .strip_prefix(";cmdline")
                        .map(|c| c.trim_start_matches(['=', ';']))
                        .unwrap_or("")
                        .to_owned(),
                };
                self.events.push(ScreenEvent::CommandStart { cmdline });
            }
            b'D' => {
                self.command_running = false;
                let status = rest.strip_prefix(';').unwrap_or("").to_owned();
                self.events.push(ScreenEvent::CommandFinished { status });
            }
            _ => {}
        }
    }
    fn file_transmission(&mut self, payload: &[u8]) {
        self.events
            .push(ScreenEvent::FileTransmission(payload.to_vec()));
    }
    fn push_dynamic_colors(&mut self) {
        self.colors.push(0);
    }
    fn pop_dynamic_colors(&mut self) {
        if self.colors.pop(0) {
            self.events.push(ScreenEvent::ColorsChanged);
        }
    }
    fn program_status_report(&mut self, payload: &[u8]) {
        self.events.push(ScreenEvent::ProgramStatus(lossy(payload)));
    }
    fn activation_token_request(&mut self, payload: &[u8]) {
        self.events
            .push(ScreenEvent::ActivationToken(lossy(payload)));
    }
    fn kitty_dcs(&mut self, name: &'static str, payload: &[u8]) {
        self.events.push(ScreenEvent::KittyDcs {
            name,
            payload: payload.to_vec(),
        });
    }
    fn push_colors(&mut self, index: u32) {
        self.colors.push(index as usize);
    }
    fn pop_colors(&mut self, index: u32) {
        if self.colors.pop(index as usize) {
            self.events.push(ScreenEvent::ColorsChanged);
        }
    }
    fn report_color_stack(&mut self) {
        let n = self.colors.stack_len();
        self.write_csi(&format!("{n};{n}#Q"));
    }

    fn request_capabilities(&mut self, kind: u8, query: &[u8]) {
        match kind {
            b'+' => self.xtgettcap(query),
            b'$' => {
                let reply = match query {
                    b" q" => {
                        let shape = match self.cursor.shape {
                            CursorShape::Default | CursorShape::Hollow => 1,
                            CursorShape::Block => {
                                if self.cursor.non_blinking {
                                    2
                                } else {
                                    0
                                }
                            }
                            CursorShape::Underline => {
                                if self.cursor.non_blinking {
                                    4
                                } else {
                                    3
                                }
                            }
                            CursorShape::Beam => {
                                if self.cursor.non_blinking {
                                    6
                                } else {
                                    5
                                }
                            }
                        };
                        format!("1$r{shape} q")
                    }
                    b"m" => {
                        let s = self.cursor.style.as_sgr(&CellStyle::default());
                        if s.is_empty() {
                            "1$rm".to_owned()
                        } else {
                            format!("1$r0;{s}m")
                        }
                    }
                    b"r" => format!("1$r{};{}r", self.margin_top + 1, self.margin_bottom + 1),
                    b"*x" => format!("1$r{}*x", self.modes.decsace as u8),
                    _ => "0$r".to_owned(),
                };
                self.write_dcs(&reply);
            }
            _ => {}
        }
    }
    fn start_pending_mode(&mut self) -> bool {
        let was = self.pending_update;
        self.pending_update = true;
        !was
    }
    fn stop_pending_mode(&mut self) -> bool {
        let was = self.pending_update;
        self.pending_update = false;
        was
    }

    fn insert_characters(&mut self, count: u32) {
        let x = self.cursor.x;
        let num = self.columns.saturating_sub(x).min(count.max(1) as usize);
        if num == 0 {
            return;
        }
        let y = self.cursor.y;
        self.insert_chars_at(x, num, y, false);
        let style = self.cursor_style_idx();
        line::apply_style(self.lb().line_mut(y), x, num, style, true);
    }
    fn repeat_character(&mut self, count: u32) {
        if self.last_graphic_char != 0 {
            let num = count.clamp(1, CSI_REP_MAX_REPETITIONS) as usize;
            let mut buf = std::mem::take(&mut self.chars_scratch);
            buf.clear();
            buf.resize(num, self.last_graphic_char);
            self.draw(&buf);
            self.chars_scratch = buf;
        }
    }
    fn cursor_up2(&mut self, count: u32) {
        self.cursor_up(count, false, -1);
    }
    fn cursor_down(&mut self, count: u32) {
        self.cursor_up(count, false, 1);
    }
    fn cursor_forward(&mut self, count: u32) {
        self.cursor_move(count, 1, false);
    }
    fn cursor_back1(&mut self, count: u32) {
        self.cursor_move(count, -1, false);
    }
    fn cursor_down1(&mut self, count: u32) {
        self.cursor_up(count, true, 1);
    }
    fn cursor_up1(&mut self, count: u32) {
        self.cursor_up(count, true, -1);
    }
    fn cursor_to_column(&mut self, column: u32) {
        let x = column.max(1) as usize - 1;
        if x != self.cursor.x {
            self.cursor.x = x;
            let in_margins = self.cursor_within_margins();
            self.ensure_bounds(false, in_margins);
        }
    }
    fn cursor_to_line(&mut self, line: u32) {
        let col = self.cursor.x as u32 + 1;
        self.cursor_position(line, col);
    }
    fn backtab(&mut self, count: u32) {
        let mut count = count.max(1);
        while count > 0 && self.cursor.x > 0 {
            count -= 1;
            let x = self.cursor.x.min(self.columns);
            let stops = self.tabstops().clone();
            self.cursor.x = (0..x).rev().find(|&i| stops[i]).unwrap_or(0);
        }
    }
    fn tabn(&mut self, count: u32) {
        for _ in 0..count.max(1) {
            let x = self.cursor.x;
            self.tab();
            if self.cursor.x == x {
                break;
            }
        }
    }
    fn cursor_position(&mut self, line: u32, column: u32) {
        Screen::cursor_position(self, line, column);
    }
    fn erase_in_display(&mut self, how: u32, private: bool) {
        self.erase_in_display_impl(how, private);
    }
    fn erase_in_line(&mut self, how: u32, private: bool) {
        self.erase_in_line_impl(how, private);
    }
    fn insert_lines(&mut self, count: u32) {
        let (top, bottom) = (self.margin_top, self.margin_bottom);
        if top <= self.cursor.y && self.cursor.y <= bottom {
            let y = self.cursor.y;
            self.lb().insert_lines(count.max(1) as usize, y, bottom);
            self.carriage_return();
        }
    }
    fn delete_lines(&mut self, count: u32) {
        let (top, bottom) = (self.margin_top, self.margin_bottom);
        if top <= self.cursor.y && self.cursor.y <= bottom {
            let y = self.cursor.y;
            self.lb().delete_lines(count.max(1) as usize, y, bottom);
            self.carriage_return();
        }
    }
    fn delete_characters(&mut self, count: u32) {
        let x = self.cursor.x;
        let num = self.columns.saturating_sub(x).min(count.max(1) as usize);
        if num == 0 {
            return;
        }
        let y = self.cursor.y;
        self.remove_chars_at(x, num, y, false);
        let style = self.cursor_style_idx();
        let columns = self.columns;
        line::apply_style(self.lb().line_mut(y), columns - num, num, style, true);
    }
    fn erase_characters(&mut self, count: u32) {
        let x = self.cursor.x;
        let num = self.columns.saturating_sub(x).min(count.max(1) as usize);
        let y = self.cursor.y;
        self.erase_cells(y, x, num, false);
    }
    fn reset_tab_stops(&mut self) {
        let t = init_tabstops(self.columns);
        *self.tabstops() = t;
    }
    fn report_device_attributes(&mut self, mode: u32, start_modifier: u8) {
        if mode == 0 {
            match start_modifier {
                // VT220 avec OSC 52.
                0 => self.write_csi("?62;52;c"),
                b'>' => {
                    let mut v = VERSION.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
                    let (major, minor) = (v.next().unwrap_or(0), v.next().unwrap_or(0));
                    self.write_csi(&format!(">1;{major};{minor}c"));
                }
                _ => {}
            }
        }
    }
    fn clear_tab_stop(&mut self, how: u32) {
        match how {
            0 => {
                let x = self.cursor.x;
                if x < self.columns {
                    self.tabstops()[x] = false;
                }
            }
            3 => self.tabstops().fill(false),
            _ => {}
        }
    }
    fn set_mode(&mut self, m: u32, private: bool) {
        self.set_mode_from_const(Self::private_mode(m, private), true);
    }
    fn reset_mode(&mut self, m: u32, private: bool) {
        self.set_mode_from_const(Self::private_mode(m, private), false);
    }
    fn save_mode(&mut self, m: u32, private: bool) {
        self.copy_specific_mode(Self::private_mode(m, private), false);
    }
    fn restore_mode(&mut self, m: u32, private: bool) {
        self.copy_specific_mode(Self::private_mode(m, private), true);
    }
    fn save_modes(&mut self) {
        for m in Self::SAVED_MODES {
            self.copy_specific_mode(m, false);
        }
    }
    fn restore_modes(&mut self) {
        for m in Self::SAVED_MODES {
            self.copy_specific_mode(m, true);
        }
    }
    fn report_device_status(&mut self, which: u32, private: bool) {
        match which {
            5 => self.write_csi("0n"),
            6 => {
                let (mut x, mut y) = (self.cursor.x, self.cursor.y);
                if x >= self.columns {
                    if y < self.lines - 1 && y != self.margin_bottom {
                        x = 0;
                        y += 1;
                    } else {
                        x -= 1;
                    }
                }
                if self.modes.decom {
                    y -= y.min(self.margin_top);
                }
                self.write_csi(&format!(
                    "{}{};{}R",
                    if private { "?" } else { "" },
                    y + 1,
                    x + 1
                ));
            }
            996 if private => self
                .events
                .push(ScreenEvent::ColorSchemePreferenceRequested),
            998 if private => self.send_visibility_report(),
            _ => {}
        }
    }
    fn report_size(&mut self, which: u32, _arg: u32) {
        let (code, h, w) = match which {
            14 => (
                4,
                self.cell_height * self.lines,
                self.cell_width * self.columns,
            ),
            16 => (6, self.cell_height, self.cell_width),
            18 => (8, self.lines, self.columns),
            _ => return,
        };
        self.write_csi(&format!("{code};{h};{w}t"));
    }
    fn manipulate_title_stack(&mut self, op: u32, which: u32) {
        self.events.push(ScreenEvent::TitleStack {
            push: op == 22,
            title: which == 0 || which == 2,
            icon: which == 0 || which == 1,
        });
    }
    fn report_key_encoding_flags(&mut self) {
        let f = self.key_encoding_flags();
        self.write_csi(&format!("?{f}u"));
    }
    fn set_key_encoding_flags(&mut self, flags: u32, how: u32) {
        let fl = self.key_flags_mut();
        let idx = fl.iter().rposition(|f| f & 0x80 != 0).unwrap_or(0);
        let q = (flags & 0x7f) as u8;
        match how {
            1 => fl[idx] = q,
            2 => fl[idx] |= q,
            3 => fl[idx] &= !q,
            _ => {}
        }
        fl[idx] |= 0x80;
    }
    fn push_key_encoding_flags(&mut self, flags: u32) {
        let q = (flags & 0x7f) as u8;
        let fl = self.key_flags_mut();
        let sz = fl.len();
        let mut current = fl.iter().rposition(|f| f & 0x80 != 0).unwrap_or(0);
        if current == sz - 1 {
            fl.copy_within(1.., 0);
        } else {
            fl[current] |= 0x80;
            current += 1;
        }
        fl[current] = 0x80 | q;
    }
    fn pop_key_encoding_flags(&mut self, count: u32) {
        let fl = self.key_flags_mut();
        let mut num = count;
        for i in (0..fl.len()).rev() {
            if num == 0 {
                break;
            }
            if fl[i] & 0x80 != 0 {
                num -= 1;
                fl[i] = 0;
            }
        }
    }
    fn set_margins(&mut self, top: u32, bottom: u32) {
        let lines = self.lines as u32;
        let top = top.max(1).min(lines) - 1;
        let bottom = if bottom == 0 {
            lines
        } else {
            bottom.min(lines)
        } - 1;
        if bottom > top {
            self.margin_top = top as usize;
            self.margin_bottom = bottom as usize;
            Screen::cursor_position(self, 1, 1);
        }
    }
    fn select_graphic_rendition(&mut self, params: &[i32], is_group: bool, region: Option<Region>) {
        match region {
            Some(r) => self.select_graphic_rendition_region(params, is_group, r),
            None => self.cursor.style.apply_sgr(params, is_group),
        }
    }
    fn decsace(&mut self, how: u32) {
        self.modes.decsace = how == 2;
    }
    fn set_cursor(&mut self, shape: u32, _secondary: u8) {
        let (s, blink) = match shape {
            0 => (CursorShape::Default, true),
            1 => (CursorShape::Block, true),
            2 => (CursorShape::Block, false),
            3 => (CursorShape::Underline, true),
            4 => (CursorShape::Underline, false),
            5 => (CursorShape::Beam, true),
            6 => (CursorShape::Beam, false),
            _ => return,
        };
        self.cursor.shape = s;
        self.cursor.non_blinking = !blink;
    }
    fn xtversion(&mut self, arg: u32) {
        if arg == 0 {
            self.write_dcs(&format!(">|HyprTerm({VERSION})"));
        }
    }
    fn scroll(&mut self, count: u32) {
        Screen::scroll(self, count);
    }
    fn reverse_scroll_and_fill_from_scrollback(&mut self, count: u32) {
        self.reverse_scroll_impl(count, true);
    }
    fn reverse_scroll(&mut self, count: u32) {
        self.reverse_scroll_impl(count, false);
    }
    fn report_mode_status(&mut self, which: u32, private: bool) {
        use mode::*;
        let m = &self.modes;
        let b = |v: bool| if v { 1 } else { 2 };
        let ans = match Self::private_mode(which, private) {
            LNM => b(m.lnm),
            IRM => b(m.irm),
            DECTCEM => b(m.dectcem),
            DECSCNM => b(m.decscnm),
            DECOM => b(m.decom),
            DECAWM => b(m.decawm),
            DECCOLM => b(m.deccolm),
            DECARM => b(m.decarm),
            DECCKM => b(m.decckm),
            BRACKETED_PASTE => b(m.bracketed_paste),
            FOCUS_TRACKING => b(m.focus_tracking),
            COLOR_PREFERENCE_NOTIFICATION => b(m.color_preference_notification),
            VISIBILITY_REPORTS => b(m.visibility_reports),
            INBAND_RESIZE_NOTIFICATION => b(m.inband_resize_notification),
            PASTE_EVENTS => b(m.paste_events),
            DETAILED_MOUSE_EVENTS => b(m.detailed_mouse_events),
            ALTERNATE_SCREEN => b(self.on_alt),
            MOUSE_BUTTON_TRACKING => b(m.mouse_tracking == MouseTracking::Button),
            MOUSE_MOTION_TRACKING => b(m.mouse_tracking == MouseTracking::Motion),
            MOUSE_MOVE_TRACKING => b(m.mouse_tracking == MouseTracking::Any),
            MOUSE_SGR_MODE => b(m.mouse_protocol == MouseProtocol::Sgr),
            MOUSE_UTF8_MODE => b(m.mouse_protocol == MouseProtocol::Utf8),
            MOUSE_SGR_PIXEL_MODE => b(m.mouse_protocol == MouseProtocol::SgrPixel),
            PENDING_UPDATE => b(self.pending_update),
            BDSM => b(m.bdsm),
            BIDI_AUTODETECT => b(m.bidi_autodetect),
            _ => 0,
        };
        self.write_csi(&format!(
            "{}{which};{ans}$y",
            if private { "?" } else { "" }
        ));
    }
    fn soft_reset(&mut self) {
        let (x, y) = (self.cursor.x, self.cursor.y);
        self.do_reset(false);
        self.cursor.x = x;
        self.cursor.y = y;
    }
}

#[cfg(test)]
mod tests;
